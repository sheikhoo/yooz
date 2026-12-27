export function PageHeader({
  title,
  detail,
}: {
  title: string;
  detail?: string;
}) {
  return (
    <div className="space-y-1">
      <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
      {detail ? <p className="max-w-3xl text-sm text-muted">{detail}</p> : null}
    </div>
  );
}
