export type LogLevel = "debug" | "info" | "warn" | "error";
export type LogMeta = Record<string, number | boolean | string>;
export type LogSink = (level: LogLevel, message: string, meta?: LogMeta) => void;

const consoleSink: LogSink = (level, message, meta) =>
  console[level](message, ...(meta ? [meta] : []));

const skip = (_message: string, _meta?: LogMeta) => {};

export function createLogger({ dev, sink = consoleSink }: { dev: boolean; sink?: LogSink }) {
  const write = (level: LogLevel) => (message: string, meta?: LogMeta) =>
    sink(level, message, meta);
  return {
    debug: dev ? write("debug") : skip,
    info: dev ? write("info") : skip,
    warn: write("warn"),
    error: write("error"),
  };
}

export type Logger = ReturnType<typeof createLogger>;
