import { AppState } from "react-native";

// Metro does not tree-shake imports, but drops a require in a dead __DEV__ branch.
export const tracer = __DEV__
  ? (require("@viiiv/client/trace") as typeof import("@viiiv/client/trace")).installTracer()
  : undefined;

if (tracer) AppState.addEventListener("change", tracer.discardFrames);
