import { render, screen } from '@testing-library/react';
import { expect, it } from 'vite-plus/test';

import { PageHeader } from '../vendor/chat/frame';

it('breaks a long title within the page header, which a phone would show cut off otherwise', () => {
    const title = 'Conversations-of-the-infrastructure-team-with-every-department-head';
    render(<PageHeader title={title} />);

    expect(screen.getByRole('heading', { level: 1, name: title }).classList).toContain('wrap-anywhere');
});
