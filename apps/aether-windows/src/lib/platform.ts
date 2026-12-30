export const isMacOS: boolean =
  typeof navigator !== "undefined" &&
  /Mac|iPhone|iPad|iPod/i.test(navigator.userAgent);

export const osLabel: string = isMacOS ? "macOS" : "Windows";
