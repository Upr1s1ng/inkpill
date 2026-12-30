/** Runs `f` when the browser has a moment, so it doesn't hold up the first screen. */
export const idle = (f: () => void) => { if ('requestIdleCallback' in window) requestIdleCallback(() => f(), { timeout: 1500 }); else setTimeout(f, 200); };
