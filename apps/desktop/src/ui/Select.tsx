import { Select as BaseSelect } from "@base-ui/react/select";
import type { Icon } from "@phosphor-icons/react";
import { CaretDownIcon } from "@phosphor-icons/react/dist/csr/CaretDown";
import { CheckIcon } from "@phosphor-icons/react/dist/csr/Check";
import { useWords } from "@viiiv/i18n";

export type Option<Value extends string = string> = {
  value: Value;
  label: string;
  // The whole name, if the label is not.
  title?: string;
  icon?: Icon;
};

// Without `none` something is always chosen.
export function Select({
  label,
  value,
  options,
  none,
  onChange,
}: {
  label: string;
  value: string | null;
  options: readonly Option[];
  none?: string;
  onChange: (value: string | null) => void;
}) {
  const t = useWords();
  const items = [...(none === undefined ? [] : [{ value: null, label: none }]), ...options];
  return (
    <BaseSelect.Root items={items} onValueChange={onChange} value={value}>
      <BaseSelect.Trigger aria-label={label} className="button plain select">
        <BaseSelect.Value placeholder={t.choose} />
        <BaseSelect.Icon>
          <CaretDownIcon />
        </BaseSelect.Icon>
      </BaseSelect.Trigger>
      <BaseSelect.Portal>
        <BaseSelect.Positioner alignItemWithTrigger={false} className="positioner" sideOffset={4}>
          <BaseSelect.Popup className="menu">
            <BaseSelect.List>
              {items.map((item) => (
                <BaseSelect.Item className="item" key={item.value} value={item.value}>
                  <BaseSelect.ItemText>{item.label}</BaseSelect.ItemText>
                  <BaseSelect.ItemIndicator>
                    <CheckIcon />
                  </BaseSelect.ItemIndicator>
                </BaseSelect.Item>
              ))}
            </BaseSelect.List>
          </BaseSelect.Popup>
        </BaseSelect.Positioner>
      </BaseSelect.Portal>
    </BaseSelect.Root>
  );
}
