"use client";

import Link from "next/link";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { FormEvent, useState } from "react";
import { api } from "@/lib/api";
import { canDeploy, canOperate } from "@/lib/permissions";
import { isDisconnected, isStale } from "@/lib/query-state";
import {
  DisconnectedState,
  EmptyState,
  ErrorState,
  LoadingState,
  StaleBanner,
} from "@/components/states";
import { StatusBadge } from "@/components/status-badge";
import { OperationPanel } from "@/components/operation-panel";
import { ConfirmDialog } from "@/components/confirm-dialog";
import { Pager } from "@/components/pager";
import { PageHeader } from "@/components/page-header";

type PendingAction = {
  id: string;
  action: "stop" | "restart" | "delete";
};

export default function ApplicationsPage() {
  const queryClient = useQueryClient();
  const [page, setPage] = useState(1);
  const [operationId, setOperationId] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<PendingAction | null>(null);
  const [name, setName] = useState("");
  const [artifactType, setArtifactType] = useState("EXECUTABLE_JAR");
  const [artifactPath, setArtifactPath] = useState("");
  const [contextPath, setContextPath] = useState("/");
  const [backendAddress, setBackendAddress] = useState("");
  const applications = useQuery({
    queryKey: ["applications", page],
    queryFn: () => api.applications(page, 20),
  });
  const me = useQuery({ queryKey: ["auth-me"], queryFn: api.me });
  const operable = canOperate(me.data?.role);
  const deployable = canDeploy(me.data?.role);

  const lifecycle = useMutation({
    mutationFn: async ({
      id,
      action,
    }: {
      id: string;
      action: "start" | "stop" | "restart" | "delete";
    }) => {
      if (action === "delete") {
        await api.deleteApplication(id);
        return null;
      }
      if (action === "start") {
        return api.startApplication(id);
      }
      if (action === "stop") {
        return api.stopApplication(id);
      }
      return api.restartApplication(id);
    },
    onSuccess: (result) => {
      if (result) {
        setOperationId(result.operationId);
      }
      void queryClient.invalidateQueries({ queryKey: ["applications"] });
      void queryClient.invalidateQueries({ queryKey: ["operations"] });
    },
  });

  const create = useMutation({
    mutationFn: () =>
      api.createApplication({
        name,
        artifactType,
        jar: artifactPath,
        contextPath: artifactType === "WAR" ? contextPath : undefined,
        backendAddress:
          artifactType === "EXECUTABLE_JAR" && backendAddress
            ? backendAddress
            : undefined,
      }),
    onSuccess: () => {
      setName("");
      setArtifactPath("");
      setBackendAddress("");
      setContextPath("/");
      void queryClient.invalidateQueries({ queryKey: ["applications"] });
    },
  });

  function onCreate(event: FormEvent) {
    event.preventDefault();
    create.mutate();
  }

  if (isDisconnected(applications.error) && !applications.data) {
    return <DisconnectedState />;
  }
  if (applications.isLoading && !applications.data) {
    return <LoadingState label="Loading applications" />;
  }
  if (applications.isError && !applications.data) {
    return (
      <ErrorState
        title="Applications unavailable"
        detail={applications.error?.message ?? "Unknown error"}
      />
    );
  }
  if (!applications.data) {
    return <LoadingState label="Loading applications" />;
  }

  return (
    <div className="space-y-5">
      <PageHeader
        title="Applications"
        detail="Register a JAR or WAR that already exists on the YOOZ server, then start it. Upload newer artifacts from Deployments."
      />
      <StaleBanner visible={isStale(applications.isError, true)} />
      {deployable ? (
        <form onSubmit={onCreate} className="yooz-panel grid gap-3 p-4 md:grid-cols-2">
          <label className="text-sm text-muted">
            Name
            <input
              className="yooz-input"
              value={name}
              onChange={(event) => setName(event.target.value)}
              required
            />
          </label>
          <label className="text-sm text-muted">
            Type
            <select
              className="yooz-input"
              value={artifactType}
              onChange={(event) => setArtifactType(event.target.value)}
            >
              <option value="EXECUTABLE_JAR">Executable JAR</option>
              <option value="WAR">WAR</option>
            </select>
          </label>
          <label className="text-sm text-muted md:col-span-2">
            Server path
            <input
              className="yooz-input"
              value={artifactPath}
              onChange={(event) => setArtifactPath(event.target.value)}
              placeholder={
                artifactType === "WAR"
                  ? "examples/war-fixtures/minimal-hello/target/minimal-hello.war"
                  : "examples/sample-spring-boot/target/sample-spring-boot-0.1.0.jar"
              }
              required
            />
          </label>
          {artifactType === "WAR" ? (
            <label className="text-sm text-muted">
              Context path
              <input
                className="yooz-input"
                value={contextPath}
                onChange={(event) => setContextPath(event.target.value)}
                required
              />
            </label>
          ) : (
            <label className="text-sm text-muted">
              Backend address
              <input
                className="yooz-input"
                value={backendAddress}
                onChange={(event) => setBackendAddress(event.target.value)}
                placeholder="127.0.0.1:18081"
              />
            </label>
          )}
          <button
            type="submit"
            className="yooz-btn-primary md:col-span-2"
            disabled={create.isPending}
          >
            {create.isPending ? "Registering…" : "Register application"}
          </button>
          {create.isError ? (
            <p className="text-sm text-danger md:col-span-2" role="alert">
              {create.error.message}
            </p>
          ) : null}
        </form>
      ) : null}
      {lifecycle.isError ? (
        <ErrorState title="Action failed" detail={lifecycle.error.message} />
      ) : null}
      <OperationPanel operationId={operationId} />
      {applications.data.items.length === 0 ? (
        <EmptyState
          title="No applications"
          detail="Register a JAR or WAR that exists on this server, then refresh."
        />
      ) : (
        <div className="yooz-panel overflow-x-auto">
          <table className="min-w-full text-left text-sm">
            <thead className="text-muted">
              <tr>
                <th className="px-4 py-3 font-medium">Name</th>
                <th className="px-4 py-3 font-medium">Type</th>
                <th className="px-4 py-3 font-medium">Version</th>
                <th className="px-4 py-3 font-medium">Status</th>
                <th className="px-4 py-3 font-medium">Route</th>
                <th className="px-4 py-3 font-medium">Actions</th>
              </tr>
            </thead>
            <tbody>
              {applications.data.items.map((application) => (
                <tr key={application.id} className="border-t border-border">
                  <td className="px-4 py-3">
                    <Link
                      className="text-primary hover:underline"
                      href={`/applications/view/?id=${encodeURIComponent(application.id)}`}
                    >
                      {application.name}
                    </Link>
                  </td>
                  <td className="px-4 py-3">{application.artifactType}</td>
                  <td className="px-4 py-3">{application.version ?? "—"}</td>
                  <td className="px-4 py-3">
                    <StatusBadge value={application.status} />
                  </td>
                  <td className="px-4 py-3">
                    {application.artifactType === "WAR"
                      ? (application.contextPath ?? "/")
                      : (application.backendAddress ?? "—")}
                  </td>
                  <td className="px-4 py-3">
                    {operable ? (
                    <div className="flex flex-wrap gap-2">
                      <ActionButton
                        label="Start"
                        onClick={() =>
                          lifecycle.mutate({ id: application.id, action: "start" })
                        }
                      />
                      <ActionButton
                        label="Stop"
                        onClick={() =>
                          setConfirm({ id: application.id, action: "stop" })
                        }
                      />
                      <ActionButton
                        label="Restart"
                        onClick={() =>
                          setConfirm({ id: application.id, action: "restart" })
                        }
                      />
                      <ActionButton
                        label="Delete"
                        danger
                        onClick={() =>
                          setConfirm({ id: application.id, action: "delete" })
                        }
                      />
                    </div>
                    ) : (
                      <span className="text-muted">Read-only on this server</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <Pager
        page={applications.data.page}
        totalPages={applications.data.totalPages}
        onPage={setPage}
      />
      {confirm ? (
        <ConfirmDialog
          title={`Confirm ${confirm.action}`}
          detail={
            confirm.action === "delete"
              ? "This undeploys the application record and stops it if it is running."
              : confirm.action === "restart"
                ? "This restarts the application process."
                : "This stops the application process."
          }
          onCancel={() => setConfirm(null)}
          onConfirm={() => {
            lifecycle.mutate({ id: confirm.id, action: confirm.action });
            setConfirm(null);
          }}
        />
      ) : null}
    </div>
  );
}

function ActionButton({
  label,
  onClick,
  danger,
}: {
  label: string;
  onClick: () => void;
  danger?: boolean;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={danger ? "yooz-btn-danger" : "yooz-btn"}
    >
      {label}
    </button>
  );
}
