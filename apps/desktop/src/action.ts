import { useMutation } from "@tanstack/react-query";

export const useAction = () => useMutation({ mutationFn: (run: () => Promise<unknown>) => run() });

export type Action = ReturnType<typeof useAction>;
