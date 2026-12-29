import { Button as BaseButton } from "@base-ui/react/button";
import { Tooltip } from "@base-ui/react/tooltip";
import { XIcon } from "@phosphor-icons/react/dist/csr/X";

type ButtonProps = BaseButton.Props & {
  className?: string;
  look?: "plain" | "strong" | "quiet";
};

export const Button = ({ look = "plain", className = "", ...props }: ButtonProps) => (
  <BaseButton className={`button ${look} ${className}`} {...props} />
);

// Its label is what a tooltip shows, together with the keys that do the same.
export const IconButton = ({
  label,
  keys,
  className = "",
  ...props
}: ButtonProps & { label: string; keys?: string }) => (
  <Tooltip.Root>
    <Tooltip.Trigger
      render={<Button aria-label={label} className={`icon ${className}`} look="quiet" {...props} />}
    />
    <Tooltip.Portal>
      <Tooltip.Positioner sideOffset={4}>
        <Tooltip.Popup className="tooltip">
          {label}
          {keys && <kbd>{keys}</kbd>}
        </Tooltip.Popup>
      </Tooltip.Positioner>
    </Tooltip.Portal>
  </Tooltip.Root>
);

// Has no tooltip, which would take the first Escape as it gets the focus of a dialog.
export const CloseButton = ({ label, ...props }: ButtonProps & { label: string }) => (
  <Button aria-label={label} className="icon" look="quiet" {...props}>
    <XIcon />
  </Button>
);
