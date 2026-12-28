// A request during a load causes one more load, and all requests end with the last one.
export function coalesce(load: () => Promise<void>) {
  let isStale = false;
  let loading: Promise<void> | null = null;

  // The flag is cleared in the same tick as the last check, so no request is lost.
  async function drain() {
    try {
      while (isStale) {
        isStale = false;
        try {
          await load();
        } catch (reason) {
          // A newer request decides the outcome.
          if (!isStale) throw reason;
        }
      }
    } finally {
      loading = null;
    }
  }

  return () => {
    isStale = true;
    loading ??= drain();
    return loading;
  };
}
