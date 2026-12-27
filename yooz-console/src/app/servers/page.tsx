"use client";

import { FormEvent, useEffect, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { ApiClientError, probeServer } from "@/lib/api";
import {
  loadRegistry,
  normalizeManagementUrl,
  notifyRegistryChanged,
  resolvedManagementUrl,
  saveRegistry,
  saveSelectedId,
  loadSelectedId,
  type RegisteredServer,
} from "@/lib/servers";
import { getToken } from "@/lib/session";
import {
  EmptyState,
  ErrorState,
  LoadingState,
} from "@/components/states";
import { StatusBadge } from "@/components/status-badge";
import { PageHeader } from "@/components/page-header";

export default function ServersPage() {
  const [servers, setServers] = useState<RegisteredServer[]>([]);
  const [label, setLabel] = useState("");
  const [url, setUrl] = useState("http://127.0.0.1:9091");
  const [formError, setFormError] = useState<string | null>(null);

  useEffect(() => {
    setServers(loadRegistry());
  }, []);

  function onRegister(event: FormEvent) {
    event.preventDefault();
    setFormError(null);
    try {
      const managementUrl = normalizeManagementUrl(url);
      const resolved = resolvedManagementUrl(managementUrl);
      const duplicate = loadRegistry().some(
        (item) => resolvedManagementUrl(item.managementUrl) === resolved,
      );
      if (duplicate) {
        throw new Error("That management URL is already registered.");
      }
      const next: RegisteredServer = {
        id: crypto.randomUUID(),
        label: label.trim() || managementUrl,
        managementUrl,
      };
      const updated = [...loadRegistry(), next];
      saveRegistry(updated);
      notifyRegistryChanged();
      setServers(updated);
      setLabel("");
    } catch (error) {
      setFormError(error instanceof Error ? error.message : "Invalid server");
    }
  }

  function removeServer(id: string) {
    const updated = loadRegistry().filter((item) => item.id !== id);
    saveRegistry(updated);
    if (loadSelectedId() === id) {
      saveSelectedId("local");
    }
    notifyRegistryChanged();
    setServers(updated);
  }

  if (!servers.length) {
    return <LoadingState label="Loading servers" />;
  }

  return (
    <div className="space-y-5">
      <PageHeader
        title="Servers"
        detail="Register YOOZ management endpoints. Remote servers must use HTTPS and their own authenticated accounts. Disconnected servers stay listed."
      />
      <form
        onSubmit={onRegister}
        className="yooz-panel grid gap-3 p-4 md:grid-cols-[1fr_2fr_auto]"
      >
        <label className="text-sm text-muted">
          Label
          <input
            className="yooz-input"
            value={label}
            onChange={(event) => setLabel(event.target.value)}
          />
        </label>
        <label className="text-sm text-muted">
          Management URL
          <input
            className="yooz-input"
            value={url}
            onChange={(event) => setUrl(event.target.value)}
            required
          />
        </label>
        <button type="submit" className="yooz-btn-primary self-end">
          Register server
        </button>
        {formError ? (
          <p className="text-sm text-danger md:col-span-3" role="alert">
            {formError}
          </p>
        ) : null}
      </form>
      <div className="grid gap-4">
        {servers.map((server) => (
          <ServerCard
            key={server.id}
            server={server}
            onSelect={() => {
              saveSelectedId(server.id);
              window.location.reload();
            }}
            onRemove={server.builtin ? undefined : () => removeServer(server.id)}
          />
        ))}
      </div>
    </div>
  );
}

function ServerCard({
  server,
  onSelect,
  onRemove,
}: {
  server: RegisteredServer;
  onSelect: () => void;
  onRemove?: () => void;
}) {
  const probe = useQuery({
    queryKey: ["server-probe", server.id, server.managementUrl],
    queryFn: () => probeServer(server),
    retry: false,
    refetchInterval: 10_000,
  });
  const signedIn = Boolean(getToken(server.id));
  const disconnected =
    probe.error instanceof ApiClientError && probe.error.disconnected;
  const unauthorized =
    probe.error instanceof ApiClientError && probe.error.status === 401;

  return (
    <article className="yooz-panel p-5">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-lg font-semibold">{server.label}</h2>
        <StatusBadge
          value={
            probe.isLoading
              ? "CHECKING"
              : disconnected
                ? "DISCONNECTED"
                : unauthorized || !signedIn
                  ? "SIGNED_OUT"
                  : probe.data?.health.status ?? "ERROR"
          }
        />
      </div>
      <p className="mt-2 text-sm text-muted">{server.managementUrl}</p>
      {probe.isLoading ? (
        <div className="mt-3">
          <LoadingState label={`Checking ${server.label}`} />
        </div>
      ) : disconnected ? (
        <p className="mt-3 text-sm text-danger" role="alert">
          Disconnected. Last known data is unavailable until this server responds.
        </p>
      ) : unauthorized || !signedIn ? (
        <p className="mt-3 text-sm text-warning">
          Sign in to this server to monitor or manage it. Roles are evaluated on
          the target server.
        </p>
      ) : probe.isError ? (
        <div className="mt-3">
          <ErrorState
            title="Server unavailable"
            detail={probe.error.message}
          />
        </div>
      ) : probe.data ? (
        <dl className="mt-4 grid gap-2 text-sm md:grid-cols-2">
          <div>
            <dt className="text-muted">Server ID</dt>
            <dd>{probe.data.info.serverId}</dd>
          </div>
          <div>
            <dt className="text-muted">Name</dt>
            <dd>{probe.data.info.name}</dd>
          </div>
          <div>
            <dt className="text-muted">Management bind</dt>
            <dd>{probe.data.info.managementBind}</dd>
          </div>
          <div>
            <dt className="text-muted">Applications</dt>
            <dd>{probe.data.health.applications.length}</dd>
          </div>
        </dl>
      ) : (
        <EmptyState title="No server data" detail="The management API returned no identity." />
      )}
      <div className="mt-4 flex gap-2">
        <button type="button" className="yooz-btn" onClick={onSelect}>
          Manage this server
        </button>
        {onRemove ? (
          <button type="button" className="yooz-btn-danger" onClick={onRemove}>
            Remove
          </button>
        ) : null}
      </div>
    </article>
  );
}
