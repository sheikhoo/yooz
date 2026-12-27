import { selectedServer } from "./servers";

const TOKEN_PREFIX = "yooz.session.token.";

const memoryTokens = new Map<string, string>();

function tokenKey(serverId = selectedServer().id): string {
  return `${TOKEN_PREFIX}${serverId}`;
}

export function getToken(serverId?: string): string | null {
  const key = tokenKey(serverId);
  const cached = memoryTokens.get(key);
  if (cached) {
    return cached;
  }
  if (typeof window === "undefined") {
    return null;
  }
  const stored = window.sessionStorage.getItem(key);
  if (stored) {
    memoryTokens.set(key, stored);
  }
  return stored;
}

export function setToken(token: string | null, serverId?: string): void {
  const key = tokenKey(serverId);
  if (typeof window === "undefined") {
    if (token) {
      memoryTokens.set(key, token);
    } else {
      memoryTokens.delete(key);
    }
    return;
  }
  if (token) {
    memoryTokens.set(key, token);
    window.sessionStorage.setItem(key, token);
  } else {
    memoryTokens.delete(key);
    window.sessionStorage.removeItem(key);
  }
}

export function clearServerToken(serverId: string): void {
  setToken(null, serverId);
}
