export function createListeners<K>() {
  const listeners = new Map<K, Set<() => void>>();
  return {
    subscribe(key: K, listener: () => void) {
      const current = listeners.get(key) ?? new Set();
      listeners.set(key, current.add(listener));
      return () => {
        current.delete(listener);
        if (current.size === 0) listeners.delete(key);
      };
    },
    notify(key: K) {
      listeners.get(key)?.forEach((listener) => listener());
    },
  };
}
