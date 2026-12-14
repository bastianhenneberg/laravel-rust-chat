export function Checkbox({
    checked,
    onCheckedChange,
}: {
    checked?: boolean;
    onCheckedChange?: (checked: boolean) => void;
}) {
    return <input type="checkbox" checked={checked} onChange={(event) => onCheckedChange?.(event.target.checked)} />;
}
