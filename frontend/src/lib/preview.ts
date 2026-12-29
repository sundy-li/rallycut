/** Preview URL for the current source. Android WebView plays a copied local file directly. */
export function previewSrc(
  projectId: string,
  sourceId: string,
  revision: number,
  path?: string,
  android = typeof navigator !== "undefined" &&
    /Android/i.test(navigator.userAgent),
): string {
  if (android && path && path.startsWith("/")) return "file://" + path;
  return `/media/source?project=${encodeURIComponent(projectId)}&v=${encodeURIComponent(sourceId)}&preview=${revision}`;
}

/** Accept a Project, or unwrap a mistaken State payload from an older Android host. */
export function projectFromApi<T>(value: T | null | undefined): T | null {
  if (value == null || typeof value !== "object") return value ?? null;
  const record = value as { video?: unknown; project?: T | null };
  if (record.video) return value;
  if (record.project) return record.project;
  return value;
}
