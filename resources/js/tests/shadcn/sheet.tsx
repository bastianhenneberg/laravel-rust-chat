import { type ComponentProps, type ReactNode } from 'react';

// Like shadcn's sheet, it closes with a button named Close.
export function Sheet({
    open,
    onOpenChange,
    children,
}: {
    open: boolean;
    onOpenChange?: (open: boolean) => void;
    children: ReactNode;
}) {
    return open ? (
        <>
            {children}
            <button type="button" onClick={() => onOpenChange?.(false)}>
                Close
            </button>
        </>
    ) : null;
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
