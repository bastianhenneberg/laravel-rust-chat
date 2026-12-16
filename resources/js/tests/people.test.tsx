import { cleanup, render } from '@testing-library/react';
import { describe, expect, it } from 'vite-plus/test';

import { MemberAvatar } from '../vendor/chat/people';

describe('MemberAvatar', () => {
    it.each([
        ['Ada Lovelace', 'AL'],
        ['E2E Ausrollen4 B', 'EB'],
        ['Ada (Test)', 'AT'],
        ['(Wartung)', 'W'],
        ['  ada  ', 'A'],
        ['Ölga 🚀 Ünal', 'ÖÜ'],
        ['🚀 Import 2', 'I2'],
        ['🚀 -', ''],
    ])('shows the initials of “%s” as “%s”, as the application’s own avatars do', (name, initials) => {
        const { container } = render(<MemberAvatar name={name} />);

        expect(container.textContent).toBe(initials);
        cleanup();
    });
});
