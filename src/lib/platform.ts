// Prefer the user agent here because WebKitGTK can report its platform as X11.
const userAgent = typeof navigator === "undefined" ? "" : navigator.userAgent;
export const isLinux = /Linux/i.test(userAgent);
export const isMac = /Macintosh/i.test(userAgent);
