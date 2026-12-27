"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import {
  Activity,
  Boxes,
  FileText,
  LayoutDashboard,
  Menu,
  Package,
  ScrollText,
  Server,
  Settings,
  X,
} from "lucide-react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { api, ApiClientError } from "@/lib/api";
import { isDisconnected } from "@/lib/query-state";
import { getToken } from "@/lib/session";
import {
  loadRegistry,
  loadSelectedId,
  saveSelectedId,
  selectedServer,
  type RegisteredServer,
} from "@/lib/servers";
import { useUiStore } from "@/lib/ui-store";
import { BrandIcon, BrandMini } from "@/components/brand";
import { LoginForm } from "@/components/login-form";

const nav = [
  { href: "/", label: "Overview", icon: LayoutDashboard },
  { href: "/servers/", label: "Servers", icon: Server },
  { href: "/applications/", label: "Applications", icon: Boxes },
  { href: "/deployments/", label: "Deployments", icon: Package },
  { href: "/monitoring/", label: "Monitoring", icon: Activity },
  { href: "/logs/", label: "Logs", icon: ScrollText },
  { href: "/audit/", label: "Audit", icon: FileText },
  { href: "/configuration/", label: "Configuration", icon: Settings },
];

export function Shell({ children }: { children: React.ReactNode }) {
  const pathname = usePathname();
  const queryClient = useQueryClient();
  const { sidebarOpen, toggleSidebar, closeSidebar } = useUiStore();
  const [ready, setReady] = useState(false);
  const [authenticated, setAuthenticated] = useState(false);
  const [servers, setServers] = useState<RegisteredServer[]>([]);
  const [selectedId, setSelectedId] = useState("local");

  useEffect(() => {
    const registry = loadRegistry();
    const selected = loadSelectedId();
    setServers(registry);
    setSelectedId(selected);
    setAuthenticated(Boolean(getToken(selected)));
    setReady(true);
  }, [pathname]);

  useEffect(() => {
    function refreshRegistry() {
      setServers(loadRegistry());
    }
    window.addEventListener("yooz-servers-changed", refreshRegistry);
    window.addEventListener("focus", refreshRegistry);
    return () => {
      window.removeEventListener("yooz-servers-changed", refreshRegistry);
      window.removeEventListener("focus", refreshRegistry);
    };
  }, []);

  const current = servers.find((item) => item.id === selectedId) ?? selectedServer();

  const status = useQuery({
    queryKey: ["auth-status", selectedId],
    queryFn: api.authStatus,
    enabled: ready && !authenticated,
  });
  const me = useQuery({
    queryKey: ["auth-me", selectedId],
    queryFn: api.me,
    enabled: ready && authenticated,
    retry: false,
    refetchInterval: (query) => (isDisconnected(query.state.error) ? 5_000 : false),
  });
  const health = useQuery({
    queryKey: ["system-health", selectedId],
    queryFn: api.health,
    refetchInterval: 10_000,
    enabled: authenticated,
  });

  useEffect(() => {
    if (me.isError && !isDisconnected(me.error)) {
      setAuthenticated(false);
    }
  }, [me.error, me.isError]);

  function switchServer(id: string) {
    saveSelectedId(id);
    setSelectedId(id);
    setAuthenticated(Boolean(getToken(id)));
    queryClient.clear();
  }

  if (!ready || (!authenticated && status.isLoading)) {
    return (
      <div className="flex min-h-screen flex-col items-center justify-center gap-4 bg-background text-muted">
        <BrandIcon className="h-14 w-14 rounded-2xl object-cover" />
        <p className="text-sm">Loading console…</p>
      </div>
    );
  }

  if (!authenticated) {
    const disconnected =
      status.error instanceof ApiClientError && status.error.disconnected;
    return (
      <LoginForm
        bootstrapRequired={Boolean(status.data?.bootstrapRequired)}
        servers={servers}
        selectedId={selectedId}
        disconnectedLabel={disconnected ? current.label : undefined}
        onSwitchServer={switchServer}
        onAuthenticated={() => {
          setAuthenticated(true);
          void queryClient.invalidateQueries();
        }}
      />
    );
  }

  const connection = health.isError || isDisconnected(me.error)
    ? isDisconnected(health.error) || isDisconnected(me.error)
      ? "Disconnected"
      : "API error"
    : health.data?.status === "UP"
      ? "Connected"
      : "Unknown";

  return (
    <div className="min-h-screen bg-background text-foreground">
      <a
        href="#main"
        className="sr-only focus:not-sr-only focus:absolute focus:left-4 focus:top-4 focus:z-50 focus:rounded-md focus:bg-surface focus:px-3 focus:py-2"
      >
        Skip to content
      </a>
      <div className="flex min-h-screen">
        <aside
          className={`fixed inset-y-0 left-0 z-40 flex w-60 flex-col border-r border-border bg-sidebar px-3 py-4 transition-transform md:static md:translate-x-0 ${
            sidebarOpen ? "translate-x-0" : "-translate-x-full"
          }`}
        >
          <div className="mb-6 flex items-center justify-between px-2">
            <BrandMini className="h-9 w-auto max-w-[150px] object-contain object-left" />
            <button
              type="button"
              className="rounded-md p-1 md:hidden"
              onClick={closeSidebar}
              aria-label="Close navigation"
            >
              <X size={18} />
            </button>
          </div>
          <nav aria-label="Primary" className="flex-1">
            <ul className="space-y-1">
              {nav.map((item) => {
                const active =
                  item.href === "/"
                    ? pathname === "/"
                    : pathname.startsWith(item.href.replace(/\/$/, ""));
                const Icon = item.icon;
                return (
                  <li key={item.href}>
                    <Link
                      href={item.href}
                      onClick={closeSidebar}
                      className={`flex items-center gap-3 rounded-lg px-3 py-2 text-sm ${
                        active
                          ? "bg-surface text-primary"
                          : "text-muted hover:bg-surface hover:text-foreground"
                      }`}
                    >
                      <Icon size={16} aria-hidden />
                      {item.label}
                    </Link>
                  </li>
                );
              })}
            </ul>
          </nav>
          <div className="mt-4 border-t border-border px-2 pt-4">
            <p className="text-xs text-muted">
              {current.label}
            </p>
            <p className="mt-1 text-sm">
              {me.data?.username ?? "operator"}
              <span className="text-muted"> · {me.data?.role ?? "unknown"}</span>
            </p>
            <button
              type="button"
              className="mt-3 text-sm text-primary"
              onClick={() => {
                void api.logout().then(() => {
                  setAuthenticated(false);
                  queryClient.clear();
                });
              }}
            >
              Sign out
            </button>
          </div>
        </aside>
        <div className="flex min-w-0 flex-1 flex-col">
          <header className="flex items-center justify-between gap-3 border-b border-border bg-sidebar px-4 py-3">
            <button
              type="button"
              className="rounded-md p-1 md:hidden"
              onClick={toggleSidebar}
              aria-label="Open navigation"
            >
              <Menu size={18} />
            </button>
            <label className="text-sm text-muted">
              Server
              <select
                className="ml-2 rounded-lg border border-border bg-background px-2 py-1.5 text-foreground"
                value={selectedId}
                onChange={(event) => switchServer(event.target.value)}
              >
                {servers.map((server) => (
                  <option key={server.id} value={server.id}>
                    {server.label}
                  </option>
                ))}
              </select>
            </label>
            <p className="text-sm">
              <span
                className={`inline-flex items-center gap-2 rounded-full border px-2.5 py-1 text-xs ${
                  connection === "Connected"
                    ? "border-success/30 text-success"
                    : "border-danger/30 text-danger"
                }`}
              >
                <span
                  className={`h-1.5 w-1.5 rounded-full ${
                    connection === "Connected" ? "bg-success" : "bg-danger"
                  }`}
                />
                {connection}
              </span>
            </p>
          </header>
          <main id="main" className="min-w-0 flex-1 p-4 md:p-8">
            {children}
          </main>
        </div>
      </div>
    </div>
  );
}
