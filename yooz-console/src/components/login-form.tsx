"use client";

import { FormEvent, useState } from "react";
import { api, ApiClientError } from "@/lib/api";
import { selectedServer, type RegisteredServer } from "@/lib/servers";
import { setToken } from "@/lib/session";
import { BrandIcon, BrandLockup, BrandPoster } from "@/components/brand";

export function LoginForm({
  bootstrapRequired,
  servers,
  selectedId,
  disconnectedLabel,
  onSwitchServer,
  onAuthenticated,
}: {
  bootstrapRequired: boolean;
  servers: RegisteredServer[];
  selectedId: string;
  disconnectedLabel?: string;
  onSwitchServer: (id: string) => void;
  onAuthenticated: () => void;
}) {
  const [username, setUsername] = useState("admin");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const server = selectedServer();

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    setPending(true);
    setError(null);
    try {
      const result = bootstrapRequired
        ? await api.bootstrap(username, password)
        : await api.login(username, password);
      setToken(result.token, server.id);
      onAuthenticated();
    } catch (caught) {
      const message =
        caught instanceof ApiClientError
          ? caught.message
          : "Authentication failed";
      setError(message);
    } finally {
      setPending(false);
    }
  }

  return (
    <div className="grid min-h-screen bg-background text-foreground lg:grid-cols-[1.1fr_0.9fr]">
      <section className="relative hidden items-center justify-center border-r border-border bg-background p-10 lg:flex">
        <BrandPoster className="max-h-[78vh] w-full max-w-3xl object-contain" />
      </section>
      <section className="flex items-center justify-center p-6">
        <form onSubmit={onSubmit} className="yooz-panel w-full max-w-md space-y-5 p-6">
          <div className="space-y-4">
            <BrandLockup className="h-20 w-auto max-w-full object-contain object-left lg:hidden" />
            <div className="hidden items-center gap-3 lg:flex">
              <BrandIcon className="h-11 w-11 rounded-xl object-cover" />
              <div>
                <p className="text-sm font-medium">YOOZ Console</p>
                <p className="text-xs text-muted">Built for Speed.</p>
              </div>
            </div>
            <div>
              <h1 className="text-2xl font-semibold tracking-tight">
                {bootstrapRequired ? "Create the first administrator" : "Sign in"}
              </h1>
              <p className="mt-2 text-sm text-muted">
                Sign in to {server.label}. Each server keeps its own account and
                role. Passwords must be at least 12 characters.
              </p>
            </div>
          </div>
          {disconnectedLabel ? (
            <p className="text-sm text-danger" role="alert">
              {disconnectedLabel} is disconnected. Choose another server or wait
              until it responds.
            </p>
          ) : null}
          <label className="block text-sm text-muted">
            Server
            <select
              className="yooz-input"
              value={selectedId}
              onChange={(event) => onSwitchServer(event.target.value)}
            >
              {(servers.length ? servers : [server]).map((item) => (
                <option key={item.id} value={item.id}>
                  {item.label}
                </option>
              ))}
            </select>
          </label>
          <label className="block text-sm text-muted">
            Username
            <input
              className="yooz-input"
              value={username}
              onChange={(event) => setUsername(event.target.value)}
              autoComplete="username"
              required
            />
          </label>
          <label className="block text-sm text-muted">
            Password
            <input
              className="yooz-input"
              type="password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
              autoComplete={bootstrapRequired ? "new-password" : "current-password"}
              minLength={12}
              required
            />
          </label>
          {error ? (
            <p className="text-sm text-danger" role="alert">
              {error}
            </p>
          ) : null}
          <button type="submit" className="yooz-btn-primary w-full py-2.5" disabled={pending}>
            {pending
              ? "Working…"
              : bootstrapRequired
                ? "Create administrator"
                : "Sign in"}
          </button>
        </form>
      </section>
    </div>
  );
}
