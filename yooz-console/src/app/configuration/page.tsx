"use client";

import { useQuery } from "@tanstack/react-query";
import { api } from "@/lib/api";
import { isDisconnected, isStale } from "@/lib/query-state";
import {
  DisconnectedState,
  ErrorState,
  LoadingState,
  StaleBanner,
} from "@/components/states";
import { PageHeader } from "@/components/page-header";

export default function ConfigurationPage() {
  const configuration = useQuery({
    queryKey: ["system-configuration"],
    queryFn: api.configuration,
  });

  if (isDisconnected(configuration.error) && !configuration.data) {
    return <DisconnectedState />;
  }
  if (configuration.isLoading && !configuration.data) {
    return <LoadingState label="Loading configuration" />;
  }
  if (configuration.isError && !configuration.data) {
    return (
      <ErrorState
        title="Configuration unavailable"
        detail={configuration.error?.message ?? "Unknown error"}
      />
    );
  }
  if (!configuration.data) {
    return <LoadingState label="Loading configuration" />;
  }

  const data = configuration.data;
  return (
    <div className="space-y-5">
      <PageHeader
        title="Configuration"
        detail="Redacted server configuration from the Management API. Secret values are not returned."
      />
      <StaleBanner visible={isStale(configuration.isError, true)} />
      <section className="yooz-panel p-5">
        <h2 className="font-semibold">Server</h2>
        <dl className="mt-4 space-y-3 text-sm">
          <Row label="Name" value={data.server.name} />
          <Row label="HTTP bind" value={data.server.httpBind} />
          <Row label="Management bind" value={data.server.managementBind} />
          <Row label="Data dir" value={data.storage.dataDir} />
          <Row label="Database" value={data.storage.database} />
          <Row label="Logs dir" value={data.storage.logsDir} />
          <Row label="Java home" value={data.java.home ?? "Default discovery"} />
          <Row label="Minimum Java" value={String(data.java.minVersion)} />
        </dl>
      </section>
      <section className="yooz-panel overflow-x-auto p-5">
        <h2 className="font-semibold">Configured applications</h2>
        {data.applications.length ? (
          <table className="mt-4 min-w-full text-left text-sm">
            <thead className="text-muted">
              <tr>
                <th className="py-2 font-medium">Name</th>
                <th className="py-2 font-medium">Path</th>
                <th className="py-2 font-medium">Auto start</th>
              </tr>
            </thead>
            <tbody>
              {data.applications.map((application) => (
                <tr key={application.id} className="border-t border-border">
                  <td className="py-2">{application.name}</td>
                  <td className="py-2 break-all">{application.jar}</td>
                  <td className="py-2">{application.autoStart ? "yes" : "no"}</td>
                </tr>
              ))}
            </tbody>
          </table>
        ) : (
          <p className="mt-3 text-sm text-muted">
            No applications are declared in the loaded TOML file.
          </p>
        )}
      </section>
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
