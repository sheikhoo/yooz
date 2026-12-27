"use client";

import { useQuery } from "@tanstack/react-query";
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

export default function OverviewPage() {
  const info = useQuery({ queryKey: ["system-info"], queryFn: api.info });
  const health = useQuery({ queryKey: ["system-health"], queryFn: api.health });
  const metrics = useQuery({ queryKey: ["system-metrics"], queryFn: api.metrics });
  const operations = useQuery({
    queryKey: ["operations"],
    queryFn: () => api.operations(1, 8),
  });

  const disconnected =
    (isDisconnected(info.error) ||
      isDisconnected(health.error) ||
      isDisconnected(metrics.error)) &&
    !info.data;
  if (disconnected) {
    return <DisconnectedState />;
  }
  if ((info.isLoading || health.isLoading || metrics.isLoading) && !info.data) {
    return <LoadingState label="Loading overview" />;
  }
  if ((info.isError || health.isError || metrics.isError) && !info.data) {
    const error = (info.error || health.error || metrics.error) as Error;
    return <ErrorState title="Overview unavailable" detail={error.message} />;
  }

  const stale =
    isStale(info.isError, Boolean(info.data)) ||
    isStale(health.isError, Boolean(health.data)) ||
    isStale(metrics.isError, Boolean(metrics.data));

  return (
    <div className="space-y-6">
      <PageHeader
        title="Overview"
        detail="Live Management API data only. Missing metrics stay unavailable."
      />
      <StaleBanner visible={stale} />
      {metrics.data?.note ? (
        <p className="text-sm text-muted">{metrics.data.note}</p>
      ) : null}
      <section className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
        <Card label="Server health" value={health.data?.status ?? "Unknown"} />
        <Card label="Active applications" value={String(metrics.data?.runningCount ?? 0)} />
        <Card label="Core CPU" value={metricLabel(metrics.data?.coreCpuPercent, "%")} />
        <Card label="Core RSS" value={metricLabel(metrics.data?.coreRssBytes)} />
        <Card label="JVM RSS" value={metricLabel(metrics.data?.jvmRssBytes)} />
        <Card
          label="Request rate"
          value={metricLabel(metrics.data?.requestsPerSecond, "/s")}
        />
        <Card
          label="P95 latency"
          value={metricLabel(metrics.data?.p95LatencyMs, " ms")}
        />
        <Card
          label="Error rate"
          value={metricLabel(metrics.data?.errorRate)}
        />
        <Card
          label="Active connections"
          value={metricLabel(metrics.data?.activeConnections)}
        />
      </section>
      <section className="grid gap-4 lg:grid-cols-2">
        <div className="yooz-panel p-5">
          <h2 className="font-semibold">Server</h2>
          <dl className="mt-4 space-y-3 text-sm">
            <Row label="Name" value={info.data?.name ?? "—"} />
            <Row label="Server ID" value={info.data?.serverId ?? "—"} />
            <Row label="Version" value={info.data?.version ?? "—"} />
            <Row label="HTTP bind" value={info.data?.httpBind ?? "—"} />
            <Row label="Management bind" value={info.data?.managementBind ?? "—"} />
            <Row label="Uptime" value={`${info.data?.uptimeSeconds ?? 0}s`} />
          </dl>
        </div>
        <div className="yooz-panel p-5">
          <h2 className="font-semibold">Recent operations</h2>
          {operations.isLoading && !operations.data ? (
            <p className="mt-3 text-sm text-muted">Loading operations…</p>
          ) : operations.isError && !operations.data ? (
            <p className="mt-3 text-sm text-danger" role="alert">
              {operations.error.message}
            </p>
          ) : operations.data?.items.length ? (
            <ul className="mt-4 space-y-3 text-sm">
              {operations.data.items.map((item) => (
                <li key={item.operationId} className="flex items-center justify-between gap-3">
                  <span>
                    {item.type} {item.targetId}
                  </span>
                  <StatusBadge value={item.status} />
                </li>
              ))}
            </ul>
          ) : (
            <div className="mt-3">
              <EmptyState
                title="No operations yet"
                detail="Start, stop, or deploy an application to see operation history."
              />
            </div>
          )}
        </div>
      </section>
    </div>
  );
}

function Card({ label, value }: { label: string; value: string }) {
  return (
    <div className="yooz-panel p-4">
      <p className="text-xs uppercase tracking-[0.14em] text-muted">{label}</p>
      <p className="mt-3 text-2xl font-semibold tracking-tight">{value}</p>
    </div>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex justify-between gap-4">
      <dt className="text-muted">{label}</dt>
      <dd className="truncate">{value}</dd>
    </div>
  );
}
