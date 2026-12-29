import { Tabs as BaseTabs } from "@base-ui/react/tabs";
import type { ReactNode } from "react";

export type Tab = { id: string; label: string; content: ReactNode };

export const Tabs = ({
  label,
  tabs,
  value,
  initial,
  onChange,
  top,
  end,
  isVertical = false,
}: {
  label: string;
  tabs: readonly Tab[];
  // Null while no tab is open.
  value?: string | null;
  initial?: string;
  onChange?: (id: string) => void;
  top?: ReactNode;
  end?: ReactNode;
  isVertical?: boolean;
}) => (
  <BaseTabs.Root
    className="tabs"
    defaultValue={initial ?? tabs[0]?.id}
    onValueChange={onChange}
    orientation={isVertical ? "vertical" : "horizontal"}
    value={value}
  >
    <div className="bar">
      {top}
      <BaseTabs.List aria-label={label} className="list">
        {tabs.map((tab) => (
          <BaseTabs.Tab className="tab" key={tab.id} value={tab.id}>
            {tab.label}
          </BaseTabs.Tab>
        ))}
      </BaseTabs.List>
      {end}
    </div>
    {tabs.map((tab) => (
      <BaseTabs.Panel className="body" key={tab.id} value={tab.id}>
        {tab.content}
      </BaseTabs.Panel>
    ))}
  </BaseTabs.Root>
);
