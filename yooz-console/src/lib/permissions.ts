export function canOperate(role: string | undefined): boolean {
  return role === "SUPER_ADMIN" || role === "ADMINISTRATOR" || role === "DEVELOPER" || role === "OPERATOR";
}

export function canDeploy(role: string | undefined): boolean {
  return role === "SUPER_ADMIN" || role === "ADMINISTRATOR" || role === "DEVELOPER";
}

export function canAdmin(role: string | undefined): boolean {
  return role === "SUPER_ADMIN" || role === "ADMINISTRATOR";
}
