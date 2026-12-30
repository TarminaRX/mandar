export function classNames(...parts: ReadonlyArray<string | false | null | undefined>): string {
  const classes: string[] = [];
  for (const part of parts) {
    if (typeof part === "string" && part.length > 0) {
      classes.push(part);
    }
  }
  return classes.join(" ");
}
