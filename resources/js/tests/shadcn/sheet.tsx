import { type ComponentProps, type ReactNode } from 'react';

export function Sheet({
    open,
    children,
}: {
    open: boolean;
    onOpenChange?: (open: boolean) => void;
    children: ReactNode;
}) {
    return open ? children : null;
}

export function SheetContent({
    side: _side,
    children,
    ...props
}: ComponentProps<'div'> & { side?: 'top' | 'right' | 'bottom' | 'left' }) {
    return (
        <div role="dialog" aria-labelledby="sheet-title" {...props}>
            {children}
        </div>
    );
}

export function SheetHeader(props: ComponentProps<'div'>) {
    return <div {...props} />;
}

export function SheetTitle({ children }: { children: ReactNode }) {
    return <h2 id="sheet-title">{children}</h2>;
}

export function SheetDescription(props: ComponentProps<'p'>) {
    return <p {...props} />;
}
