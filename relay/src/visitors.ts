type Limiter = { limit: (options: { key: string }) => Promise<{ success: boolean }> };

export type VisitorEnv = { RATE_LIMITER?: Limiter };

// One customer often gets a whole /48 of IPv6, so all of it counts as one.
export function networkOf(ip: string) {
  if (!ip.includes(":")) return ip;
  const [first = "", second = "", third = ""] = ip.split("::")[0]!.split(":");
  return `${first}:${second}:${third}::/48`;
}

// A limiter that is missing or broken keeps nobody out, since the Relay has to work without it.
export async function mayEnter(request: Request, { RATE_LIMITER: limiter }: VisitorEnv) {
  if (!limiter) return true;
  try {
    const key = networkOf(request.headers.get("CF-Connecting-IP") ?? "unknown");
    return (await limiter.limit({ key })).success;
  } catch (error) {
    console.error("the rate limiter failed", error);
    return true;
  }
}
