import { type SVGProps } from 'react';

// The few symbols of the chat's buttons, drawn here so the pages need no icon package: each is decorative, the button
// it sits in carries the words.

function Icon(props: SVGProps<SVGSVGElement>) {
    return (
        <svg
            aria-hidden
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth={2}
            strokeLinecap="round"
            strokeLinejoin="round"
            className="size-4"
            {...props}
        />
    );
}

export function PaperclipIcon() {
    return (
        <Icon>
            <path d="m21.4 11.1-9.2 9.2a6 6 0 0 1-8.5-8.5l9.2-9.2a4 4 0 0 1 5.7 5.7l-9.2 9.2a2 2 0 0 1-2.8-2.8l8.5-8.5" />
        </Icon>
    );
}

export function MicrophoneIcon() {
    return (
        <Icon>
            <rect x="9" y="2" width="6" height="12" rx="3" />
            <path d="M19 10v1a7 7 0 0 1-14 0v-1M12 18v4" />
        </Icon>
    );
}

export function PlayIcon() {
    return (
        <Icon fill="currentColor">
            <path d="M7 4v16l13-8z" />
        </Icon>
    );
}

export function PauseIcon() {
    return (
        <Icon fill="currentColor">
            <rect x="6" y="4" width="4" height="16" rx="1" />
            <rect x="14" y="4" width="4" height="16" rx="1" />
        </Icon>
    );
}

export function ClockIcon() {
    return (
        <Icon>
            <circle cx="12" cy="12" r="10" />
            <path d="M12 6v6l4 2" />
        </Icon>
    );
}

export function ArrowLeftIcon() {
    return (
        <Icon>
            <path d="m12 19-7-7 7-7" />
            <path d="M19 12H5" />
        </Icon>
    );
}

export function PinIcon() {
    return (
        <Icon>
            <path d="M12 17v5" />
            <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
        </Icon>
    );
}
