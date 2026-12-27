export type Page<T> = {
  items: T[];
  page: number;
  size: number;
  totalItems: number;
  totalPages: number;
};

export type ApiErrorBody = {
  error: {
    code: string;
    message: string;
    requestId: string;
    details?: { field: string; reason: string }[];
  };
};

export type SystemInfo = {
  name: string;
  version: string;
  phase: number;
  serverId: string;
  managementBind: string;
  httpBind: string;
  uptimeSeconds: number;
};

export type SystemHealth = {
  status: string;
  applications: { id: string; status: string }[];
};

export type SystemMetrics = {
  applicationCount: number;
  runningCount: number;
  uptimeSeconds: number;
  coreCpuPercent: number | null;
  coreRssBytes: number | null;
  jvmRssBytes?: number | null;
  requestCount?: number;
  requestsPerSecond?: number;
  averageLatencyMs?: number | null;
  p95LatencyMs?: number | null;
  errorRate?: number | null;
  activeConnections?: number;
  proxyErrorCount?: number;
  backendHealth?: { id: string; state: string }[] | null;
  note?: string;
};

export type AuthStatus = {
  bootstrapRequired: boolean;
  authenticated: boolean;
};

export type LoginResult = {
  token: string;
  username: string;
  role: string;
};

export type AuthMe = {
  username: string;
  role: string;
  userId: string;
};

export type Application = {
  id: string;
  name: string;
  artifactType: string;
  version: string | null;
  status: string;
  javaHome: string | null;
  backendAddress: string | null;
  contextPath?: string | null;
  deploymentId: string | null;
  jar: string;
  jvmArgs: string[];
  args: string[];
  envKeys: string[];
  createdAt: string;
  updatedAt: string;
  revision: number;
};

export type Deployment = {
  id: string;
  applicationId: string;
  artifactName: string;
  artifactType: string;
  artifactChecksum: string | null;
  version: string | null;
  storagePath: string;
  status: string;
  createdAt: string;
  activatedAt: string | null;
  sizeBytes: number | null;
  previousDeploymentId: string | null;
};

export type Operation = {
  operationId: string;
  type: string;
  targetType: string;
  targetId: string;
  status: string;
  progress: number | null;
  createdAt: string;
  startedAt: string | null;
  completedAt: string | null;
  resultSummary: string | null;
  safeErrorCode: string | null;
  safeErrorMessage: string | null;
  resource: string;
};

export type AcceptedOperation = {
  operationId: string;
  status: string;
  resource: string;
};

export type ApplicationLogs = {
  items: string[];
};

export type ApplicationMetrics = {
  id: string;
  status: string;
  pid: number | null;
  restartCount: number;
  cpuPercent: number | null;
  rssBytes: number | null;
  uptimeSeconds?: number | null;
  health?: string;
  backendHealth?: string | null;
  note?: string;
};

export type ApplicationJvm = {
  id: string;
  javaHome: string | null;
  executable: string;
  majorVersion: number;
  version: string;
  heapUsedBytes?: number | null;
  threadCount?: number | null;
  jmxAvailable?: boolean;
};

export type SystemMetricsHistory = {
  items: {
    elapsedSeconds: number;
    requestCount: number;
    requestsPerSecond: number;
    p95LatencyMs: number;
    errorRate: number;
  }[];
  retained: number;
};

export type SystemConfiguration = {
  server: {
    name: string;
    httpBind: string;
    managementBind: string;
  };
  storage: {
    dataDir: string;
    database: string;
    logsDir: string;
  };
  java: {
    home: string | null;
    minVersion: number;
  };
  applications: {
    id: string;
    name: string;
    jar: string;
    envKeys: string[];
    jvmArgs: string[];
    autoStart: boolean;
  }[];
};

export type AuditEvent = {
  id: string;
  timestamp: string;
  actor: string;
  action: string;
  targetType: string | null;
  targetId: string | null;
  requestId: string | null;
  result: string;
};
