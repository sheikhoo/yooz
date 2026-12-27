export type RegisteredServer = {
  id: string;
  label: string;
  managementUrl: string;
  builtin?: boolean;
};

const REGISTRY_KEY = "yooz.servers";
const SELECTED_KEY = "yooz.servers.selected";

export function defaultApiBase(): string {
  return process.env.NEXT_PUBLIC_API_BASE?.replace(/\/$/, "") || "/api/v1";
}

export function localServer(): RegisteredServer {
  return {
    id: "local",
    label: "Local",
    managementUrl: defaultApiBase(),
    builtin: true,
  };
}

export function normalizeManagementUrl(input: string): string {
  const trimmed = input.trim().replace(/\/$/, "");
  if (!trimmed) {
    throw new Error("Management URL is required.");
  }
  if (trimmed.startsWith("//")) {
    throw new Error("Management URL must be an absolute http(s) URL.");
  }
  if (trimmed.startsWith("/")) {
    return trimmed.endsWith("/api/v1") ? trimmed : `${trimmed}/api/v1`.replace(/\/{2,}/g, "/");
  }
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw new Error("Management URL must be an absolute http(s) URL.");
  }
  if (parsed.username || parsed.password) {
    throw new Error("Management URL must not include credentials.");
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    throw new Error("Management URL must use http or https.");
  }
  const host = parsed.hostname.replace(/^\[|\]$/g, "");
  const loopback = host === "localhost" || host === "127.0.0.1" || host === "::1";
  if (!loopback && parsed.protocol !== "https:") {
    throw new Error("Remote management URLs must use HTTPS.");
  }
  const path = parsed.pathname.replace(/\/$/, "");
  parsed.pathname = path.endsWith("/api/v1") ? path : `${path}/api/v1`;
  parsed.hash = "";
  parsed.search = "";
  return parsed.toString().replace(/\/$/, "");
}

export function loadRegistry(): RegisteredServer[] {
  const local = localServer();
  if (typeof window === "undefined") {
    return [local];
  }
  try {
    const raw = window.localStorage.getItem(REGISTRY_KEY);
    const parsed = raw ? (JSON.parse(raw) as RegisteredServer[]) : [];
    const extras = parsed.filter(
      (item) => item.id !== "local" && item.managementUrl && item.label,
    );
    return [local, ...extras];
  } catch {
    return [local];
  }
}

export function saveRegistry(servers: RegisteredServer[]): void {
  if (typeof window === "undefined") {
    return;
  }
  const extras = servers.filter((item) => item.id !== "local");
  window.localStorage.setItem(REGISTRY_KEY, JSON.stringify(extras));
}

export function loadSelectedId(): string {
  if (typeof window === "undefined") {
    return "local";
  }
  return window.sessionStorage.getItem(SELECTED_KEY) || "local";
}

export function saveSelectedId(id: string): void {
  if (typeof window === "undefined") {
    return;
  }
  window.sessionStorage.setItem(SELECTED_KEY, id);
}

export function selectedServer(): RegisteredServer {
  const registry = loadRegistry();
  const selected = loadSelectedId();
  return registry.find((item) => item.id === selected) ?? registry[0] ?? localServer();
}

export function resolvedManagementUrl(url: string): string {
  if (url.startsWith("/") && typeof window !== "undefined") {
    return `${window.location.origin}${url.endsWith("/api/v1") ? url : `${url}/api/v1`}`;
  }
  return url;
}

export function notifyRegistryChanged(): void {
  if (typeof window === "undefined") {
    return;
  }
  window.dispatchEvent(new Event("yooz-servers-changed"));
}
