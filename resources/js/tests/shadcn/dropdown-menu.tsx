import { type ComponentProps, type ReactNode } from 'react';

// The menu's items always shown, as buttons: a test chooses one without opening the menu first.
export function DropdownMenu({ children }: { children: ReactNode }) {
    return <div>{children}</div>;
}

export function DropdownMenuTrigger({ children }: { asChild?: boolean; children: ReactNode }) {
    return children;
}

export function DropdownMenuContent({ children }: { align?: 'start' | 'center' | 'end'; children: ReactNode }) {
    return <div role="menu">{children}</div>;
}

export function DropdownMenuItem({
    onSelect,
    variant: _variant,
    children,
    ...props
}: Omit<ComponentProps<'button'>, 'onSelect'> & {
    onSelect?: (event: Event) => void;
    variant?: 'default' | 'destructive';
}) {
    return (
        <button type="button" role="menuitem" {...props} onClick={() => onSelect?.(new Event('select'))}>
            {children}
        </button>
    );
}

export function DropdownMenuSeparator() {
    return <hr />;
}
