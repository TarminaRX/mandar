use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use dashmap::DashMap;
use tokio::sync::oneshot;

use crate::error::ProxyError;
use crate::types::{FlowId, InterceptDecision, PendingIntercept};

pub struct ParkedIntercept {
    pub pending: PendingIntercept,
    pub responder: oneshot::Sender<InterceptDecision>,
}

#[derive(Clone, Default)]
pub struct InterceptQueue {
    parked: Arc<DashMap<FlowId, ParkedIntercept>>,
    closed: Arc<AtomicBool>,
}

impl InterceptQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn enqueue(&self, pending: PendingIntercept) -> oneshot::Receiver<InterceptDecision> {
        let (sender, receiver) = oneshot::channel();
        self.parked.insert(
            pending.flow_id,
            ParkedIntercept {
                pending,
                responder: sender,
            },
        );
        receiver
    }

    pub fn list_pending(&self) -> Vec<PendingIntercept> {
        let mut pending_items: Vec<PendingIntercept> = self
            .parked
            .iter()
            .map(|entry| entry.value().pending.clone())
            .collect();
        pending_items.sort_by_key(|item| item.flow_id.0);
        pending_items
    }

    pub fn pending_count(&self) -> usize {
        self.parked.len()
    }

    /// Forgets a paused message that nobody waits for any more.
    pub fn discard(&self, flow_id: FlowId) {
        self.parked.remove(&flow_id);
    }

    /// Nothing may stay paused while the proxy is off.
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        self.forward_all_pending();
    }

    pub fn reopen(&self) {
        self.closed.store(false, Ordering::SeqCst);
    }

    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub fn resolve(&self, flow_id: FlowId, decision: InterceptDecision) -> Result<(), ProxyError> {
        decision.validate()?;

        let removed_intercept = self.parked.remove_if(&flow_id, |_, parked| {
            !(parked.pending.body_truncated && decision.replaces_body())
        });
        let Some((_, parked)) = removed_intercept else {
            if self.parked.contains_key(&flow_id) {
                return Err(ProxyError::Validation(
                    "body is too large to edit, only its headers can change".to_owned(),
                ));
            }
            return Err(ProxyError::InterceptNotFound(flow_id));
        };

        parked
            .responder
            .send(decision)
            .map_err(|_| ProxyError::InterceptClosed)
    }

    pub fn forward_all_pending(&self) -> Vec<FlowId> {
        let mut pending_flow_ids: Vec<FlowId> =
            self.parked.iter().map(|entry| *entry.key()).collect();
        pending_flow_ids.sort_by_key(|flow_id| flow_id.0);

        let mut forwarded_flow_ids = Vec::new();
        for flow_id in pending_flow_ids {
            let Some((_, parked)) = self.parked.remove(&flow_id) else {
                continue;
            };
            let _ = parked.responder.send(InterceptDecision::ForwardOriginal);
            forwarded_flow_ids.push(flow_id);
        }

        forwarded_flow_ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Direction;

    fn pending_intercept(flow_id: u64, direction: Direction) -> PendingIntercept {
        PendingIntercept {
            flow_id: FlowId(flow_id),
            direction,
            started_at_ms: 1_700_000_000_000,
            method: "GET".to_owned(),
            url: "https://example.com/api".to_owned(),
            protocol: "HTTP/1.1".to_owned(),
            status: None,
            headers: Vec::new(),
            body_text: None,
            body_base64: String::new(),
            is_binary: false,
            body_truncated: false,
        }
    }

    #[test]
    fn enqueue_lists_pending_sorted_by_flow_id() {
        let queue = InterceptQueue::new();
        let receiver_three = queue.enqueue(pending_intercept(3, Direction::Request));
        let receiver_one = queue.enqueue(pending_intercept(1, Direction::Response));
        let receiver_two = queue.enqueue(pending_intercept(2, Direction::Request));

        assert_eq!(queue.pending_count(), 3);
        let pending_ids: Vec<u64> = queue
            .list_pending()
            .into_iter()
            .map(|item| item.flow_id.0)
            .collect();
        assert_eq!(pending_ids, vec![1, 2, 3]);

        drop(receiver_one);
        drop(receiver_two);
        drop(receiver_three);
    }

    #[tokio::test]
    async fn resolve_delivers_forward_original_and_drop_decisions() {
        let queue = InterceptQueue::new();

        let receiver = queue.enqueue(pending_intercept(10, Direction::Request));
        assert!(queue
            .resolve(FlowId(10), InterceptDecision::ForwardOriginal)
            .is_ok());
        assert_eq!(
            receiver.await.expect("decision received"),
            InterceptDecision::ForwardOriginal
        );
        assert_eq!(queue.pending_count(), 0);

        let receiver = queue.enqueue(pending_intercept(11, Direction::Response));
        assert!(queue.resolve(FlowId(11), InterceptDecision::Drop).is_ok());
        assert_eq!(
            receiver.await.expect("decision received"),
            InterceptDecision::Drop
        );
        assert_eq!(queue.pending_count(), 0);
    }

    #[tokio::test]
    async fn resolve_delivers_modified_decisions() {
        let queue = InterceptQueue::new();
        let receiver = queue.enqueue(pending_intercept(20, Direction::Request));

        let decision = InterceptDecision::ForwardModified {
            method: Some("POST".to_owned()),
            url: Some("https://example.com/v2".to_owned()),
            status: None,
            headers: Vec::new(),
            body_text: Some("updated".to_owned()),
            body_base64: None,
        };
        assert!(queue.resolve(FlowId(20), decision.clone()).is_ok());
        assert_eq!(receiver.await.expect("decision received"), decision);
    }

    #[test]
    fn resolve_missing_flow_returns_not_found() {
        let queue = InterceptQueue::new();
        let error = queue
            .resolve(FlowId(99), InterceptDecision::ForwardOriginal)
            .expect_err("missing flow");

        assert!(matches!(error, ProxyError::InterceptNotFound(FlowId(99))));
        assert_eq!(queue.pending_count(), 0);
    }

    #[test]
    fn resolve_after_receiver_dropped_returns_closed() {
        let queue = InterceptQueue::new();
        let receiver = queue.enqueue(pending_intercept(30, Direction::Request));
        drop(receiver);

        let error = queue
            .resolve(FlowId(30), InterceptDecision::ForwardOriginal)
            .expect_err("receiver dropped");
        assert!(matches!(error, ProxyError::InterceptClosed));
        assert_eq!(queue.pending_count(), 0);
    }

    #[tokio::test]
    async fn forward_all_pending_drains_queue_and_sends_forward_original() {
        let queue = InterceptQueue::new();
        let receiver_five = queue.enqueue(pending_intercept(5, Direction::Request));
        let receiver_two = queue.enqueue(pending_intercept(2, Direction::Response));
        let receiver_nine = queue.enqueue(pending_intercept(9, Direction::Request));

        let forwarded = queue.forward_all_pending();
        assert_eq!(forwarded, vec![FlowId(2), FlowId(5), FlowId(9)]);
        assert_eq!(queue.pending_count(), 0);
        assert!(queue.list_pending().is_empty());

        assert_eq!(
            receiver_five.await.expect("decision"),
            InterceptDecision::ForwardOriginal
        );
        assert_eq!(
            receiver_two.await.expect("decision"),
            InterceptDecision::ForwardOriginal
        );
        assert_eq!(
            receiver_nine.await.expect("decision"),
            InterceptDecision::ForwardOriginal
        );

        assert!(queue.forward_all_pending().is_empty());
    }

    #[tokio::test]
    async fn forward_all_pending_handles_dropped_receivers() {
        let queue = InterceptQueue::new();
        let dropped_receiver = queue.enqueue(pending_intercept(1, Direction::Request));
        let live_receiver = queue.enqueue(pending_intercept(2, Direction::Request));
        drop(dropped_receiver);

        let forwarded = queue.forward_all_pending();
        assert_eq!(forwarded, vec![FlowId(1), FlowId(2)]);
        assert_eq!(
            live_receiver.await.expect("decision"),
            InterceptDecision::ForwardOriginal
        );
        assert_eq!(queue.pending_count(), 0);
    }

    #[tokio::test]
    async fn enqueue_same_flow_replaces_existing_channel() {
        let queue = InterceptQueue::new();
        let first_receiver = queue.enqueue(pending_intercept(7, Direction::Request));
        let second_receiver = queue.enqueue(pending_intercept(7, Direction::Request));

        assert_eq!(queue.pending_count(), 1);
        assert!(first_receiver.await.is_err());

        assert!(queue
            .resolve(FlowId(7), InterceptDecision::ForwardOriginal)
            .is_ok());
        assert_eq!(
            second_receiver.await.expect("second decision"),
            InterceptDecision::ForwardOriginal
        );
    }
}
