export function BrandLockup({
  className = "",
  priority = false,
}: {
  className?: string;
  priority?: boolean;
}) {
  return (
    // Static export serves these files from /brand without a Node image optimizer.
    // eslint-disable-next-line @next/next/no-img-element
    <img
      src="/brand/lockup.png"
      alt="YOOZ Application Server"
      className={className}
      {...(priority ? { fetchPriority: "high" as const } : {})}
    />
  );
}

export function BrandMini({ className = "" }: { className?: string }) {
  return (
    // eslint-disable-next-line @next/next/no-img-element
    <img src="/brand/mini-logo.png" alt="YOOZ" className={className} />
  );
}

export function BrandIcon({ className = "" }: { className?: string }) {
  return (
    // eslint-disable-next-line @next/next/no-img-element
    <img src="/brand/app-icon.png" alt="" className={className} />
  );
}

export function BrandPoster({ className = "" }: { className?: string }) {
  return (
    // eslint-disable-next-line @next/next/no-img-element
    <img
      src="/brand/poster.jpg"
      alt="YOOZ. Built for Speed."
      className={className}
    />
  );
}
