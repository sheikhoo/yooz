export function LoadingState({ label = "Loading" }: { label?: string }) {
  return (
    <div className="yooz-panel p-6 text-sm text-muted" role="status">
      {label}…
    </div>
  );
}

export function EmptyState({ title, detail }: { title: string; detail: string }) {
  return (
    <div className="yooz-panel p-6">
      <h2 className="font-semibold">{title}</h2>
      <p className="mt-2 text-sm text-muted">{detail}</p>
    </div>
  );
}

export function ErrorState({
  title,
  detail,
}: {
  title: string;
  detail: string;
}) {
  return (
    <div className="rounded-xl border border-danger/40 bg-surface p-6" role="alert">
      <h2 className="font-semibold text-danger">{title}</h2>
      <p className="mt-2 text-sm text-muted">{detail}</p>
    </div>
  );
}

export function DisconnectedState() {
  return (
    <ErrorState
      title="Console disconnected"
      detail="The Management API is unreachable. Check that YOOZ is running on the management listener."
    />
  );
}

export function StaleBanner({ visible }: { visible: boolean }) {
  if (!visible) {
    return null;
  }
  return (
    <div className="rounded-lg border border-warning/40 bg-surface px-3 py-2 text-sm text-warning">
      Showing stale data. The latest refresh failed.
    </div>
  );
}
