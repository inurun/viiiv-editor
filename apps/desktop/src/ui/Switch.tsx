import { Switch as BaseSwitch } from "@base-ui/react/switch";

export const Switch = ({
  label,
  isLabelHidden = false,
  isOn,
  isDisabled = false,
  onChange,
}: {
  label: string;
  isLabelHidden?: boolean;
  isOn: boolean;
  isDisabled?: boolean;
  onChange: (isOn: boolean) => void;
}) => (
  <label className="inline">
    {!isLabelHidden && <span className="grow">{label}</span>}
    <BaseSwitch.Root
      aria-label={label}
      checked={isOn}
      className="switch"
      disabled={isDisabled}
      onCheckedChange={onChange}
    >
      <BaseSwitch.Thumb className="thumb" />
    </BaseSwitch.Root>
  </label>
);
