"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { FormEvent, useState } from "react";
import { api } from "@/lib/api";
import { canDeploy } from "@/lib/permissions";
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

export default function DeploymentsPage() {
  const queryClient = useQueryClient();
  const [page, setPage] = useState(1);
  const [operationId, setOperationId] = useState<string | null>(null);
  const [applicationId, setApplicationId] = useState("");
  const [version, setVersion] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const [confirm, setConfirm] = useState<{
    id: string;
    kind: "activate" | "rollback";
  } | null>(null);
  const deployments = useQuery({
    queryKey: ["deployments", page],
    queryFn: () => api.deployments(page, 20),
  });
  const applications = useQuery({
    queryKey: ["applications", "all"],
    queryFn: () => api.applications(1, 100),
  });
  const me = useQuery({ queryKey: ["auth-me"], queryFn: api.me });
  const deployable = canDeploy(me.data?.role);
  const selected = applications.data?.items.find(
    (application) => application.id === applicationId,
  );
  const accept =
    selected?.artifactType === "WAR"
      ? ".war,application/java-archive"
      : selected?.artifactType === "EXECUTABLE_JAR"
        ? ".jar,application/java-archive"
        : ".jar,.war,application/java-archive";

  const upload = useMutation({
    mutationFn: () => {
      if (!file) {
        throw new Error("Choose a JAR or WAR file first.");
      }
      return api.uploadDeployment(applicationId, file, version || undefined);
    },
    onSuccess: () => {
      setFile(null);
      void queryClient.invalidateQueries({ queryKey: ["deployments"] });
    },
  });
  const action = useMutation({
    mutationFn: ({ id, kind }: { id: string; kind: "activate" | "rollback" }) =>
      kind === "activate" ? api.activateDeployment(id) : api.rollbackDeployment(id),
    onSuccess: (result) => {
      setOperationId(result.operationId);
      void queryClient.invalidateQueries({ queryKey: ["deployments"] });
      void queryClient.invalidateQueries({ queryKey: ["applications"] });
      void queryClient.invalidateQueries({ queryKey: ["operations"] });
    },
  });

  function onSubmit(event: FormEvent) {
    event.preventDefault();
    upload.mutate();
  }

  if (isDisconnected(deployments.error) && !deployments.data) {
    return <DisconnectedState />;
  }
  if (deployments.isLoading && !deployments.data) {
    return <LoadingState label="Loading deployments" />;
  }
  if (deployments.isError && !deployments.data) {
    return (
      <ErrorState
        title="Deployments unavailable"
        detail={deployments.error?.message ?? "Unknown error"}
      />
    );
  }
  if (!deployments.data) {
    return <LoadingState label="Loading deployments" />;
  }

  return (
    <div className="space-y-5">
      <PageHeader
        title="Deployments"
        detail="Upload an immutable JAR or WAR, then activate or roll back without overwriting a running file in place. WAR support is a documented subset, not a Servlet compatibility claim."
      />
      <StaleBanner visible={isStale(deployments.isError, true)} />
      {deployable ? (
      <form
        onSubmit={onSubmit}
        className="yooz-panel grid gap-3 p-4 md:grid-cols-2"
      >
        <label className="text-sm text-muted">
          Application
          <select
            className="yooz-input"
            value={applicationId}
            onChange={(event) => setApplicationId(event.target.value)}
            required
          >
            <option value="">Select application</option>
            {applications.data?.items.map((application) => (
              <option key={application.id} value={application.id}>
                {application.name} ({application.artifactType})
              </option>
            ))}
          </select>
        </label>
        <label className="text-sm text-muted">
          Version
          <input
            className="yooz-input"
            value={version}
            onChange={(event) => setVersion(event.target.value)}
          />
        </label>
        <label className="text-sm text-muted md:col-span-2">
          JAR or WAR file
          <input
            className="mt-2 w-full text-sm"
            type="file"
            accept={accept}
            onChange={(event) => setFile(event.target.files?.[0] ?? null)}
            required
          />
        </label>
        <button
          type="submit"
          className="yooz-btn-primary md:col-span-2"
          disabled={upload.isPending}
        >
          {upload.isPending ? "Uploading…" : "Upload and validate"}
        </button>
        {upload.isError ? (
          <p className="text-sm text-danger md:col-span-2" role="alert">
            {upload.error.message}
          </p>
        ) : null}
        {upload.isSuccess ? (
          <p className="text-sm text-success md:col-span-2">
            Uploaded {upload.data.artifactName} with checksum {upload.data.artifactChecksum}.
          </p>
        ) : null}
      </form>
      ) : (
        <p className="text-sm text-muted">Deployments are read-only for this server role.</p>
      )}
      {action.isError ? (
        <ErrorState title="Deployment action failed" detail={action.error.message} />
      ) : null}
      <OperationPanel operationId={operationId} />
      {deployments.data.items.length === 0 ? (
        <EmptyState
          title="No deployments"
          detail="Upload a JAR or WAR to create the first immutable deployment."
        />
      ) : (
        <div className="yooz-panel overflow-x-auto">
          <table className="min-w-full text-left text-sm">
            <thead className="text-muted">
              <tr>
                <th className="px-4 py-3 font-medium">Artifact</th>
                <th className="px-4 py-3 font-medium">Application</th>
                <th className="px-4 py-3 font-medium">Status</th>
                <th className="px-4 py-3 font-medium">Checksum</th>
                <th className="px-4 py-3 font-medium">Actions</th>
              </tr>
            </thead>
            <tbody>
              {deployments.data.items.map((deployment) => (
                <tr key={deployment.id} className="border-t border-border">
                  <td className="px-4 py-3">{deployment.artifactName}</td>
                  <td className="px-4 py-3">{deployment.applicationId}</td>
                  <td className="px-4 py-3">
                    <StatusBadge value={deployment.status} />
                  </td>
                  <td className="px-4 py-3 font-mono text-xs" title={deployment.artifactChecksum ?? undefined}>
                    {deployment.artifactChecksum
                      ? `${deployment.artifactChecksum.slice(0, 12)}…`
                      : "—"}
                  </td>
                  <td className="px-4 py-3">
                    {deployable ? (
                    <div className="flex flex-wrap gap-2">
                      <button
                        type="button"
                        className="yooz-btn"
                        onClick={() =>
                          setConfirm({ id: deployment.id, kind: "activate" })
                        }
                      >
                        Activate
                      </button>
                      <button
                        type="button"
                        className="yooz-btn"
                        onClick={() =>
                          setConfirm({ id: deployment.id, kind: "rollback" })
                        }
                      >
                        Rollback
                      </button>
                    </div>
                    ) : (
                      <span className="text-muted">Read-only</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <Pager
        page={deployments.data.page}
        totalPages={deployments.data.totalPages}
        onPage={setPage}
      />
      {confirm ? (
        <ConfirmDialog
          title={`Confirm ${confirm.kind}`}
          detail={
            confirm.kind === "activate"
              ? "This starts the selected immutable deployment. The currently running artifact is not overwritten in place."
              : "This rolls back to the previous deployment recorded for this version."
          }
          onCancel={() => setConfirm(null)}
          onConfirm={() => {
            action.mutate(confirm);
            setConfirm(null);
          }}
        />
      ) : null}
    </div>
  );
}
