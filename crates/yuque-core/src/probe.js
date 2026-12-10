async () => {
  if (location.origin !== "https://www.yuque.com") return 0;
  try {
    const response = await fetch("/api/mine", {
      credentials: "same-origin",
      cache: "no-store",
      redirect: "error",
      headers: { Accept: "application/json" }
    });
    if (response.status === 401) return 2;
    if (!response.ok) return 0;
    const body = await response.json();
    const user = body?.data;
    // Only explicit user identity is accepted. An empty list, generic success,
    // or unfamiliar schema must not authenticate a session.
    if (!user || Array.isArray(user) || typeof user !== "object") return 0;
    if (!Number.isSafeInteger(user.id) || user.id <= 0) return 0;
    if (typeof user.login !== "string" || !user.login.trim()) return 0;
    return 1;
  } catch {
    return 0;
  }
}
