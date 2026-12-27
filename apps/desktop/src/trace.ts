import { installTracer } from "@viiiv/client/trace";

export const tracer = import.meta.env.DEV ? installTracer() : undefined;
