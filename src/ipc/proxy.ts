import { validateProxyConfig } from "../domain/ruleValidation";
import type {
  AppResult,
  CaExportFormat,
  CaInfo,
  ImpersonationProfileInfo,
  ProxyConfig,
  ProxyStatus,
} from "../domain/types";
import { createIpcError, invokeCommand } from "./client";

export function startProxy(): Promise<AppResult<ProxyStatus>> {
  return invokeCommand<ProxyStatus>("start_proxy");
}

export function stopProxy(): Promise<AppResult<ProxyStatus>> {
  return invokeCommand<ProxyStatus>("stop_proxy");
}

export function getProxyStatus(): Promise<AppResult<ProxyStatus>> {
  return invokeCommand<ProxyStatus>("get_proxy_status");
}

export function getProxyConfig(): Promise<AppResult<ProxyConfig>> {
  return invokeCommand<ProxyConfig>("get_proxy_config");
}

export async function updateProxyConfig(config: ProxyConfig): Promise<AppResult<ProxyConfig>> {
  const validationError = validateProxyConfig(config);
  if (validationError !== null) {
    return {
      ok: false,
      error: createIpcError("validation_error", validationError),
    };
  }

  return invokeCommand<ProxyConfig>("update_proxy_config", { config });
}

export function listImpersonationProfiles(): Promise<
  AppResult<readonly ImpersonationProfileInfo[]>
> {
  return invokeCommand<readonly ImpersonationProfileInfo[]>("list_impersonation_profiles");
}

export function getCaInfo(): Promise<AppResult<CaInfo>> {
  return invokeCommand<CaInfo>("get_ca_info");
}

export function exportCaCert(
  format: CaExportFormat,
  destinationPath: string,
): Promise<AppResult<string>> {
  return invokeCommand<string>("export_ca_cert", { format, destinationPath });
}

export function regenerateCaCert(): Promise<AppResult<CaInfo>> {
  return invokeCommand<CaInfo>("regenerate_ca_cert");
}

export function setInterceptEnabled(enabled: boolean): Promise<AppResult<void>> {
  return invokeCommand<void>("set_intercept_enabled", { enabled });
}
