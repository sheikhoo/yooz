import { getToken, setToken } from "./session";
import { selectedServer } from "./servers";
import type {
  AcceptedOperation,
  ApiErrorBody,
  Application,
  ApplicationLogs,
  ApplicationMetrics,
  ApplicationJvm,
  AuthMe,
  AuthStatus,
  Deployment,
  LoginResult,
  Operation,
  Page,
  SystemConfiguration,
  SystemHealth,
  SystemInfo,
  SystemMetrics,
  SystemMetricsHistory,
  AuditEvent,
} from "./types";

export class ApiClientError extends Error {
  readonly status: number;
  readonly code: string;
  readonly requestId: string;
  readonly disconnected: boolean;

  constructor(options: {
    message: string;
    status: number;
    code: string;
    requestId: string;
    disconnected?: boolean;
  }) {
    super(options.message);
    this.name = "ApiClientError";
    this.status = options.status;
    this.code = options.code;
    this.requestId = options.requestId;
    this.disconnected = options.disconnected ?? false;
  }
}

export function apiBase(): string {
  return selectedServer().managementUrl;
}

async function parseError(response: Response): Promise<ApiClientError> {
  try {
    const body = (await response.json()) as ApiErrorBody;
    return new ApiClientError({
      message: body.error?.message || response.statusText,
      status: response.status,
      code: body.error?.code || "HTTP_ERROR",
      requestId: body.error?.requestId || "unknown",
    });
  } catch {
    return new ApiClientError({
      message: response.statusText || "request failed",
      status: response.status,
      code: "HTTP_ERROR",
      requestId: "unknown",
    });
  }
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  let response: Response;
  try {
    const token = getToken();
    response = await fetch(`${apiBase()}${path}`, {
      ...init,
      headers: {
        Accept: "application/json",
        ...(init?.body instanceof FormData
          ? {}
          : { "Content-Type": "application/json" }),
        ...(token ? { Authorization: `Bearer ${token}` } : {}),
        ...init?.headers,
      },
    });
  } catch {
    throw new ApiClientError({
      message: "Management API is unreachable.",
      status: 0,
      code: "DISCONNECTED",
      requestId: "none",
      disconnected: true,
    });
  }

  if (!response.ok) {
    throw await parseError(response);
  }
  if (response.status === 204) {
    return undefined as T;
  }
  return (await response.json()) as T;
}

export const api = {
  authStatus: () => request<AuthStatus>("/auth/status"),
  bootstrap: (username: string, password: string) =>
    request<LoginResult>("/auth/bootstrap", {
      method: "POST",
      body: JSON.stringify({ username, password }),
    }),
  login: (username: string, password: string) =>
    request<LoginResult>("/auth/login", {
      method: "POST",
      body: JSON.stringify({ username, password }),
    }),
  logout: async () => {
    try {
      await request<{ ok: boolean }>("/auth/logout", { method: "POST" });
    } finally {
      setToken(null);
    }
  },
  me: () => request<AuthMe>("/auth/me"),
  info: () => request<SystemInfo>("/system/info"),
  health: () => request<SystemHealth>("/system/health"),
  metrics: () => request<SystemMetrics>("/system/metrics/summary"),
  metricsHistory: () => request<SystemMetricsHistory>("/system/metrics/history"),
  configuration: () => request<SystemConfiguration>("/system/configuration"),
  audit: (page = 1, size = 20) =>
    request<Page<AuditEvent>>(`/audit?page=${page}&size=${size}`),
  applications: (page = 1, size = 20) =>
    request<Page<Application>>(`/applications?page=${page}&size=${size}`),
  createApplication: (payload: {
    name: string;
    artifactType: string;
    jar: string;
    contextPath?: string;
    backendAddress?: string;
    version?: string;
  }) =>
    request<Application>("/applications", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  application: (id: string) => request<Application>(`/applications/${id}`),
  applicationLogs: (id: string, query?: string, level?: string) => {
    const params = new URLSearchParams();
    if (query) {
      params.set("q", query);
    }
    if (level) {
      params.set("level", level);
    }
    const suffix = params.toString() ? `?${params.toString()}` : "";
    return request<ApplicationLogs>(`/applications/${id}/logs${suffix}`);
  },
  applicationMetrics: (id: string) =>
    request<ApplicationMetrics>(`/applications/${id}/metrics`),
  applicationJvm: (id: string) =>
    request<ApplicationJvm>(`/applications/${id}/jvm`),
  startApplication: (id: string) =>
    request<AcceptedOperation>(`/applications/${id}/start`, { method: "POST" }),
  stopApplication: (id: string) =>
    request<AcceptedOperation>(`/applications/${id}/stop`, { method: "POST" }),
  restartApplication: (id: string) =>
    request<AcceptedOperation>(`/applications/${id}/restart`, {
      method: "POST",
    }),
  deleteApplication: (id: string) =>
    request<void>(`/applications/${id}`, { method: "DELETE" }),
  deployments: (page = 1, size = 20) =>
    request<Page<Deployment>>(`/deployments?page=${page}&size=${size}`),
  uploadDeployment: (applicationId: string, file: File, version?: string) => {
    const body = new FormData();
    body.set("applicationId", applicationId);
    body.set("file", file);
    if (version) {
      body.set("version", version);
    }
    return request<Deployment>("/deployments", { method: "POST", body });
  },
  activateDeployment: (id: string) =>
    request<AcceptedOperation>(`/deployments/${id}/activate`, { method: "POST" }),
  rollbackDeployment: (id: string) =>
    request<AcceptedOperation>(`/deployments/${id}/rollback`, { method: "POST" }),
  operation: (id: string) => request<Operation>(`/operations/${id}`),
  operations: (page = 1, size = 10) =>
    request<Page<Operation>>(`/operations?page=${page}&size=${size}`),
};

export async function probeServer(server: {
  id: string;
  managementUrl: string;
}): Promise<{ info: SystemInfo; health: SystemHealth }> {
  const token = getToken(server.id);
  const headers: Record<string, string> = { Accept: "application/json" };
  if (token) {
    headers.Authorization = `Bearer ${token}`;
  }
  let infoResponse: Response;
  let healthResponse: Response;
  try {
    infoResponse = await fetch(`${server.managementUrl}/system/info`, { headers });
    healthResponse = await fetch(`${server.managementUrl}/system/health`, { headers });
  } catch {
    throw new ApiClientError({
      message: "Management API is unreachable.",
      status: 0,
      code: "DISCONNECTED",
      requestId: "none",
      disconnected: true,
    });
  }
  if (!infoResponse.ok) {
    throw await parseError(infoResponse);
  }
  if (!healthResponse.ok) {
    throw await parseError(healthResponse);
  }
  return {
    info: (await infoResponse.json()) as SystemInfo,
    health: (await healthResponse.json()) as SystemHealth,
  };
}

export function metricLabel(value: number | null | undefined, unit = ""): string {
  if (value === null || value === undefined) {
    return "Unavailable";
  }
  return `${value}${unit}`;
}
