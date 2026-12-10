async () => {
  if (location.origin !== "https://www.yuque.com") return 0;
  try {
    const response = await fetch("/api/mine/books", {
      credentials: "same-origin",
      cache: "no-store",
      redirect: "error",
      headers: { Accept: "application/json" }
    });
    if (response.status === 401) return 2;
    if (!response.ok) return 0;
    const body = await response.json();
    return Array.isArray(body?.data) ? 1 : 0;
  } catch {
    return 0;
  }
}
