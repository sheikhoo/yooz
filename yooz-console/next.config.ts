import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  output: "export",
  trailingSlash: true,
  images: {
    unoptimized: true,
  },
  env:
    process.env.NODE_ENV === "development"
      ? {
          NEXT_PUBLIC_API_BASE:
            process.env.NEXT_PUBLIC_API_BASE ?? "http://127.0.0.1:9090/api/v1",
        }
      : {},
};

export default nextConfig;
