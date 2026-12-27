"use client";

import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { api } from "@/lib/api";
import { canAdmin } from "@/lib/permissions";
import { isDisconnected, isStale } from "@/lib/query-state";
import {
  DisconnectedState,
  EmptyState,
  ErrorState,
  LoadingState,
  StaleBanner,
} from "@/components/states";
import { Pager } from "@/components/pager";
import { PageHeader } from "@/components/page-header";

export default function AuditPage() {
  const [page, setPage] = useState(1);
  const me = useQuery({ queryKey: ["auth-me"], queryFn: api.me });
  const allowed = canAdmin(me.data?.role);
  const audit = useQuery({
    queryKey: ["audit", page],
    queryFn: () => api.audit(page, 20),
    enabled: allowed,
  });

  if (me.isLoading && !me.data) {
    return <LoadingState label="Loading audit access" />;
  }
  if (!allowed) {
    return (
      <ErrorState
        title="Audit access denied"
        detail="Administrator or Super Admin role is required."
      />
    );
  }
  if (isDisconnected(audit.error) && !audit.data) {
    return <DisconnectedState />;
  }
  if (audit.isLoading && !audit.data) {
    return <LoadingState label="Loading audit events" />;
  }
  if (audit.isError && !audit.data) {
    return (
      <ErrorState
        title="Audit unavailable"
        detail={audit.error?.message ?? "Unknown error"}
      />
    );
  }
  if (!audit.data) {
    return <LoadingState label="Loading audit events" />;
  }

  return (
    <div className="space-y-5">
      <PageHeader
        title="Audit logs"
        detail="Privileged management actions recorded by the selected server."
      />
      <StaleBanner visible={isStale(audit.isError, true)} />
      {audit.data.items.length === 0 ? (
        <EmptyState
          title="No audit events"
          detail="Login, deployment, and lifecycle actions appear here."
        />
      ) : (
        <div className="yooz-panel overflow-x-auto">
          <table className="min-w-full text-left text-sm">
            <thead className="text-muted">
              <tr>
                <th className="px-4 py-3 font-medium">Time</th>
                <th className="px-4 py-3 font-medium">Actor</th>
                <th className="px-4 py-3 font-medium">Action</th>
                <th className="px-4 py-3 font-medium">Target</th>
                <th className="px-4 py-3 font-medium">Result</th>
              </tr>
            </thead>
            <tbody>
              {audit.data.items.map((event) => (
                <tr key={event.id} className="border-t border-border">
                  <td className="px-4 py-3">{event.timestamp}</td>
                  <td className="px-4 py-3">{event.actor}</td>
                  <td className="px-4 py-3">{event.action}</td>
                  <td className="px-4 py-3">
                    {event.targetType ?? "—"} {event.targetId ?? ""}
                  </td>
                  <td className="px-4 py-3">{event.result}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
      <Pager
        page={audit.data.page}
        totalPages={audit.data.totalPages}
        onPage={setPage}
      />
    </div>
  );
}
