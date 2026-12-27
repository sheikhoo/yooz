const tones: Record<string, string> = {
  RUNNING: "border-success/30 bg-success/10 text-success",
  UP: "border-success/30 bg-success/10 text-success",
  SUCCEEDED: "border-success/30 bg-success/10 text-success",
  STARTING: "border-warning/30 bg-warning/10 text-warning",
  STOPPING: "border-warning/30 bg-warning/10 text-warning",
  ACCEPTED: "border-warning/30 bg-warning/10 text-warning",
  VALIDATED: "border-primary/30 bg-primary/10 text-primary",
  ACTIVE: "border-success/30 bg-success/10 text-success",
  UNHEALTHY: "border-warning/30 bg-warning/10 text-warning",
  FAILED: "border-danger/30 bg-danger/10 text-danger",
  STOPPED: "border-border bg-background text-muted",
  DISCONNECTED: "border-danger/30 bg-danger/10 text-danger",
  SIGNED_OUT: "border-warning/30 bg-warning/10 text-warning",
  CHECKING: "border-border bg-background text-muted",
  ERROR: "border-danger/30 bg-danger/10 text-danger",
};

export function StatusBadge({ value }: { value: string }) {
  return (
    <span
      className={`inline-flex rounded-full border px-2 py-0.5 text-xs font-medium ${
        tones[value] ?? "border-border text-foreground"
      }`}
    >
      {value}
    </span>
  );
}
