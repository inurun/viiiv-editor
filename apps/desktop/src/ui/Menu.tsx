import { ContextMenu as BaseContextMenu } from "@base-ui/react/context-menu";
import { Menu as BaseMenu } from "@base-ui/react/menu";
import type { MouseEvent, ReactElement, ReactNode } from "react";

export type MenuItem = { label: string; keys?: string; isDisabled?: boolean; run: () => void };

const Items = ({ items }: { items: readonly MenuItem[] }) =>
  items.map(({ label, keys, isDisabled = false, run }) => (
    <BaseMenu.Item className="item" disabled={isDisabled} key={label} onClick={run}>
      {label}
      {keys && <kbd>{keys}</kbd>}
    </BaseMenu.Item>
  ));

export const Menu = ({ trigger, items }: { trigger: ReactElement; items: readonly MenuItem[] }) => (
  <BaseMenu.Root>
    <BaseMenu.Trigger render={trigger} />
    <BaseMenu.Portal>
      <BaseMenu.Positioner align="end" className="positioner" sideOffset={4}>
        <BaseMenu.Popup className="menu">
          <Items items={items} />
        </BaseMenu.Popup>
      </BaseMenu.Positioner>
    </BaseMenu.Portal>
  </BaseMenu.Root>
);

export const ContextMenu = ({
  className,
  items,
  onOpen,
  children,
}: {
  className?: string;
  items: readonly MenuItem[];
  onOpen: (event: MouseEvent) => void;
  children: ReactNode;
}) => (
  <BaseContextMenu.Root>
    <BaseContextMenu.Trigger className={className} onContextMenu={onOpen}>
      {children}
    </BaseContextMenu.Trigger>
    <BaseContextMenu.Portal>
      <BaseContextMenu.Positioner className="positioner">
        <BaseContextMenu.Popup className="menu">
          <Items items={items} />
        </BaseContextMenu.Popup>
      </BaseContextMenu.Positioner>
    </BaseContextMenu.Portal>
  </BaseContextMenu.Root>
);
