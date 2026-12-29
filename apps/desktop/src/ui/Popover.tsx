import { Popover as BasePopover } from "@base-ui/react/popover";
import type { ReactElement, ReactNode } from "react";

export const Popover = ({
  title,
  trigger,
  isOpen,
  onOpenChange,
  side = "bottom",
  children,
}: {
  title: string;
  trigger: ReactElement;
  isOpen?: boolean;
  onOpenChange?: (isOpen: boolean) => void;
  side?: "bottom" | "left";
  children: ReactNode;
}) => (
  <BasePopover.Root onOpenChange={onOpenChange} open={isOpen}>
    <BasePopover.Trigger render={trigger} />
    <BasePopover.Portal>
      <BasePopover.Positioner
        align={side === "left" ? "center" : "start"}
        className="positioner"
        side={side}
        sideOffset={4}
      >
        <BasePopover.Popup className="popover">
          <BasePopover.Title>{title}</BasePopover.Title>
          {children}
        </BasePopover.Popup>
      </BasePopover.Positioner>
    </BasePopover.Portal>
  </BasePopover.Root>
);
