import { ApiClientError } from "./api";

export function isDisconnected(error: unknown): boolean {
  return error instanceof ApiClientError && error.disconnected;
}

export function isStale(isError: boolean, hasData: boolean): boolean {
  return isError && hasData;
}
