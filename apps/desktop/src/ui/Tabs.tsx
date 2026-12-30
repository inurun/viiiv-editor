import { Tabs as BaseTabs } from "@base-ui/react/tabs";
import { useWords } from "@viiiv/i18n";
import { Fragment, type ReactNode } from "react";

// `count` stands behind the label if there is something. `group` stands above the first tab that has it.
export type Tab = { id: string; label: string; count?: number; group?: string; content: ReactNode };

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
}) => {
  const t = useWords();
  return (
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
          {tabs.map((tab, at) => (
            <Fragment key={tab.id}>
              {tab.group && tab.group !== tabs[at - 1]?.group && (
                <span className="group note">{tab.group}</span>
              )}
              <BaseTabs.Tab className="tab" value={tab.id}>
                {tab.label}
                {!!tab.count && (
                  <>
                    {" "}
                    <span className="note">{t.count(tab.count)}</span>
                  </>
                )}
              </BaseTabs.Tab>
            </Fragment>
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
};
