import { Head } from '@inertiajs/react';
import { type ReactNode } from 'react';

/** The header across the full width of the chat's page, with its actions beside the title. */
export function PageHeader({
    title,
    description,
    actions,
}: {
    title: string;
    description?: string;
    actions?: ReactNode;
}) {
    return (
        <header className="flex flex-wrap items-end justify-between gap-4">
            <Head title={title} />
            <div className="grid min-w-0 gap-1">
                <h1 className="text-xl font-semibold wrap-anywhere">{title}</h1>
                {description && <p className="text-sm text-muted-foreground">{description}</p>}
            </div>
            {actions && <div className="flex flex-wrap items-center gap-2">{actions}</div>}
        </header>
    );
}
