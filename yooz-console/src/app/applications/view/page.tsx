"use client";

import { useQuery } from "@tanstack/react-query";
import { useSearchParams } from "next/navigation";
import { Suspense, useState } from "react";
import { api, metricLabel } from "@/lib/api";
import { isDisconnected, isStale } from "@/lib/query-state";
import {
  DisconnectedState,
  EmptyState,
  ErrorState,
  LoadingState,
  StaleBanner,
} from "@/components/states";
import { StatusBadge } from "@/components/status-badge";
import { PageHeader } from "@/components/page-header";

export default function ApplicationDetailPage() {
  return (
    <Suspense fallback={<LoadingState label="Loading application" />}>
      <ApplicationDetail />
    </Suspense>
  );
}

function ApplicationDetail() {
  const params = useSearchParams();
  const id = params.get("id");
  const application = useQuery({
    queryKey: ["application", id],
    queryFn: () => api.application(id as string),
    enabled: Boolean(id),
  });
  const [logQuery, setLogQuery] = useState("");
  const [logLevel, setLogLevel] = useState("");
  const logs = useQuery({
    queryKey: ["application-logs", id, logQuery, logLevel],
    queryFn: () => api.applicationLogs(id as string, logQuery, logLevel),
    enabled: Boolean(id),
  });
  const metrics = useQuery({
    queryKey: ["application-metrics", id],
    queryFn: () => api.applicationMetrics(id as string),
    enabled: Boolean(id),
  });
  const jvm = useQuery({
    queryKey: ["application-jvm", id],
    queryFn: () => api.applicationJvm(id as string),
    enabled: Boolean(id),
  });

  if (!id) {
    return (
      <EmptyState
        title="No application selected"
        detail="Open an application from the Applications table."
      />
    );
  }
  if (isDisconnected(application.error) && !application.data) {
    return <DisconnectedState />;
  }
  if (application.isLoading && !application.data) {
    return <LoadingState label="Loading application" />;
  }
  if (application.isError && !application.data) {
    return (
      <ErrorState
        title="Application unavailable"
        detail={application.error?.message ?? "Unknown error"}
      />
    );
  }
  if (!application.data) {
    return <LoadingState label="Loading application" />;
  }

  const app = application.data;
  return (
    <div className="space-y-5">
      <PageHeader title={app.name} detail={app.id} />
      <StaleBanner visible={isStale(application.isError, true)} />
      <section className="yooz-panel p-5">
        <dl className="grid gap-3 text-sm md:grid-cols-2">
          <Item label="Status" value={<StatusBadge value={app.status} />} />
          <Item label="Type" value={app.artifactType} />
          <Item label="Version" value={app.version ?? "—"} />
          <Item label="Deployment" value={app.deploymentId ?? "—"} />
          <Item label="Backend" value={app.backendAddress ?? "—"} />
          <Item label="Context path" value={app.contextPath ?? "—"} />
          <Item label="Artifact path" value={app.jar} />
          <Item
            label="Java"
            value={
              jvm.isError
                ? "Unavailable"
                : (jvm.data?.version ?? app.javaHome ?? "Default discovery")
            }
          />
          <Item label="CPU" value={metricLabel(metrics.data?.cpuPercent, "%")} />
          <Item label="Memory" value={metricLabel(metrics.data?.rssBytes)} />
          <Item label="PID" value={metrics.data?.pid ? String(metrics.data.pid) : "Unavailable"} />
          <Item
            label="Uptime"
            value={metricLabel(metrics.data?.uptimeSeconds, " s")}
          />
          <Item
            label="Restarts"
            value={
              metrics.data?.restartCount === undefined
                ? "Unavailable"
                : String(metrics.data.restartCount)
            }
          />
          <Item
            label="Backend health"
            value={metrics.data?.backendHealth ?? "Unavailable"}
          />
          <Item
            label="Heap used"
            value={metricLabel(jvm.data?.heapUsedBytes)}
          />
          <Item
            label="Threads"
            value={metricLabel(jvm.data?.threadCount)}
          />
          <Item label="Environment keys" value={app.envKeys.join(", ") || "None"} />
        </dl>
        {metrics.data?.note ? (
          <p className="mt-3 text-sm text-muted">{metrics.data.note}</p>
        ) : null}
      </section>
      <section className="yooz-panel p-5">
        <h2 className="font-semibold">Recent logs</h2>
        <div className="mt-3 flex flex-wrap gap-3">
          <label className="text-sm text-muted">
            Filter
            <input
              className="yooz-input ml-2 inline-block w-auto"
              value={logQuery}
              onChange={(event) => setLogQuery(event.target.value)}
            />
          </label>
          <label className="text-sm text-muted">
            Level
            <input
              className="yooz-input ml-2 inline-block w-auto"
              value={logLevel}
              onChange={(event) => setLogLevel(event.target.value)}
              placeholder="INFO"
            />
          </label>
        </div>
        {logs.isLoading && !logs.data ? (
          <p className="mt-2 text-sm text-muted">Loading logs…</p>
        ) : logs.isError && !logs.data ? (
          <p className="mt-2 text-sm text-danger">{logs.error.message}</p>
        ) : logs.data?.items.length ? (
          <pre className="mt-3 max-h-80 overflow-auto whitespace-pre-wrap text-xs text-muted">
            {logs.data.items.join("\n")}
          </pre>
        ) : (
          <p className="mt-2 text-sm text-muted">No retained log lines.</p>
        )}
      </section>
    </div>
  );
}

function Item({ label, value }: { label: string; value: React.ReactNode }) {
  return (
    <div>
      <dt className="text-muted">{label}</dt>
      <dd className="break-all">{value}</dd>
    </div>
  );
}
