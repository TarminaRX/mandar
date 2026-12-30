export function resolveRowNavigation(
  key: string,
  currentIndex: number,
  rowCount: number,
): number | null {
  if (rowCount === 0) {
    return null;
  }

  switch (key) {
    case "ArrowDown":
      return Math.min(rowCount - 1, currentIndex + 1);
    case "ArrowUp":
      return Math.max(0, currentIndex - 1);
    case "Home":
      return 0;
    case "End":
      return rowCount - 1;
    default:
      return null;
  }
}
