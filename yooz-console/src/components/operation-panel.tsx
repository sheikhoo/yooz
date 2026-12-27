"use client";

import { useQuery } from "@tanstack/react-query";
import { api } from "@/lib/api";
import { StatusBadge } from "./status-badge";

export function OperationPanel({ operationId }: { operationId: string | null }) {
  const query = useQuery({
    queryKey: ["operation", operationId],
    queryFn: () => api.operation(operationId as string),
    enabled: Boolean(operationId),
    refetchInterval: (current) => {
      const status = current.state.data?.status;
      return status === "ACCEPTED" || status === "RUNNING" ? 750 : false;
    },
  });

  if (!operationId) {
    return null;
  }
  if (query.isLoading && !query.data) {
    return <p className="text-sm text-muted">Checking operation {operationId}…</p>;
  }
  if (query.isError || !query.data) {
    return (
      <p className="text-sm text-danger" role="alert">
        Unable to load operation {operationId}.
      </p>
    );
  }

  const operation = query.data;
  const progress =
    operation.progress === null || operation.progress === undefined
      ? "Progress unavailable"
      : `${operation.progress}%`;

  return (
    <section className="yooz-panel p-4" aria-live="polite">
      <h2 className="font-semibold">Operation {operation.operationId}</h2>
      <p className="mt-2 text-sm">
        {operation.type} · <StatusBadge value={operation.status} /> · {progress}
      </p>
      {operation.resultSummary ? (
        <p className="mt-1 text-sm text-muted">{operation.resultSummary}</p>
      ) : null}
      {operation.safeErrorMessage ? (
        <p className="mt-1 text-sm text-danger">{operation.safeErrorMessage}</p>
      ) : null}
    </section>
  );
}
