import { Toggle } from "@base-ui/react/toggle";
import { ToggleGroup as BaseToggleGroup } from "@base-ui/react/toggle-group";

import type { Option } from "./Select";

export const Toggles = ({
  label,
  values,
  options,
  onPress,
}: {
  label: string;
  values: readonly string[];
  options: readonly Option[];
  onPress: (value: string) => void;
}) => (
  <BaseToggleGroup aria-label={label} className="toggles" multiple value={values}>
    {options.map((option) => (
      <Toggle
        className="toggle"
        key={option.value}
        onPressedChange={() => onPress(option.value)}
        aria-label={option.title}
        title={option.title ?? option.label}
        value={option.value}
      >
        {option.icon && <option.icon weight={values.includes(option.value) ? "fill" : "regular"} />}
        <span className="label">{option.label}</span>
      </Toggle>
    ))}
  </BaseToggleGroup>
);

// One of the options is always chosen.
export const Choice = <Value extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: Value;
  options: readonly Option<Value>[];
  onChange: (value: Value) => void;
}) => (
  <Toggles
    label={label}
    onPress={(pressed) => pressed !== value && onChange(pressed as Value)}
    options={options}
    values={[value]}
  />
);
