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
import { PageHeader } from "@/components/page-header";

export default function MonitoringPage() {
  const metrics = useQuery({
    queryKey: ["system-metrics"],
    queryFn: api.metrics,
    refetchInterval: 5_000,
  });
  const history = useQuery({
    queryKey: ["system-metrics-history"],
    queryFn: api.metricsHistory,
    refetchInterval: 5_000,
  });
  const applications = useQuery({
    queryKey: ["applications", "monitoring"],
    queryFn: () => api.applications(1, 100),
  });

  if (isDisconnected(metrics.error) && !metrics.data) {
    return <DisconnectedState />;
  }
  if (metrics.isLoading && !metrics.data) {
    return <LoadingState label="Loading monitoring" />;
  }
  if (metrics.isError && !metrics.data) {
    return (
      <ErrorState
        title="Monitoring unavailable"
        detail={metrics.error?.message ?? "Unknown error"}
      />
    );
  }

  return (
    <div className="space-y-5">
      <PageHeader
        title="Monitoring"
        detail="Core and JVM process metrics stay separate. Missing samples remain unavailable."
      />
      <StaleBanner visible={isStale(metrics.isError, true)} />
      <section className="grid gap-3 md:grid-cols-2 xl:grid-cols-4">
        <Card label="Core CPU" value={metricLabel(metrics.data?.coreCpuPercent, "%")} />
        <Card label="Core RSS" value={metricLabel(metrics.data?.coreRssBytes)} />
        <Card label="JVM RSS" value={metricLabel(metrics.data?.jvmRssBytes)} />
        <Card
          label="Requests/sec"
          value={metricLabel(metrics.data?.requestsPerSecond, "/s")}
        />
        <Card
          label="Average latency"
          value={metricLabel(metrics.data?.averageLatencyMs, " ms")}
        />
        <Card
          label="P95 latency"
          value={metricLabel(metrics.data?.p95LatencyMs, " ms")}
        />
        <Card label="Error rate" value={metricLabel(metrics.data?.errorRate)} />
        <Card
          label="Active connections"
          value={metricLabel(metrics.data?.activeConnections)}
        />
      </section>
      <section className="yooz-panel overflow-x-auto p-5">
        <h2 className="font-semibold">Request history</h2>
        {history.data?.items.length ? (
          <table className="mt-4 min-w-full text-left text-sm">
            <thead className="text-muted">
              <tr>
                <th className="py-2 font-medium">Elapsed</th>
                <th className="py-2 font-medium">Requests</th>
                <th className="py-2 font-medium">Rate</th>
                <th className="py-2 font-medium">P95</th>
                <th className="py-2 font-medium">Error rate</th>
              </tr>
            </thead>
            <tbody>
              {history.data.items.map((sample) => (
                <tr key={sample.elapsedSeconds} className="border-t border-border">
                  <td className="py-2">{sample.elapsedSeconds}s</td>
                  <td className="py-2">{sample.requestCount}</td>
                  <td className="py-2">{sample.requestsPerSecond}</td>
                  <td className="py-2">{sample.p95LatencyMs} ms</td>
                  <td className="py-2">{sample.errorRate}</td>
                </tr>
              ))}
            </tbody>
          </table>
        ) : (
          <div className="mt-3">
            <EmptyState
              title="No retained samples"
              detail="History appears after the metrics sampler records request traffic."
            />
          </div>
        )}
      </section>
      <section className="yooz-panel overflow-x-auto p-5">
        <h2 className="font-semibold">Applications</h2>
        {applications.data?.items.length ? (
          <table className="mt-4 min-w-full text-left text-sm">
            <thead className="text-muted">
              <tr>
                <th className="py-2 font-medium">Name</th>
                <th className="py-2 font-medium">Type</th>
                <th className="py-2 font-medium">Status</th>
              </tr>
            </thead>
            <tbody>
              {applications.data.items.map((application) => (
                <tr key={application.id} className="border-t border-border">
                  <td className="py-2">{application.name}</td>
                  <td className="py-2">{application.artifactType}</td>
                  <td className="py-2">{application.status}</td>
                </tr>
              ))}
            </tbody>
          </table>
        ) : (
          <p className="mt-3 text-sm text-muted">No applications registered.</p>
        )}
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
