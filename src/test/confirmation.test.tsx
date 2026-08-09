import { describe, expect, it, vi } from 'vitest';
import { screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { ConfirmationModal } from '../components/ConfirmationModal';
import { renderWithI18n } from './helpers';

describe('ConfirmationModal', () => {
  it('focuses the safe cancel action and confirms only after an explicit click', async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    const onClose = vi.fn();
    renderWithI18n(
      <ConfirmationModal
        eyebrow="Permanent deletion"
        title="Delete this monitor permanently?"
        description="Monitor history is deleted; the authorization connection remains."
        subject="Work · Codex"
        confirmLabel="Delete permanently"
        cancelLabel="Cancel"
        pending={false}
        onConfirm={onConfirm}
        onClose={onClose}
      />,
    );
    const cancelButtons = screen.getAllByRole('button', { name: 'Cancel' });
    expect(cancelButtons[1]).toHaveFocus();
    expect(onConfirm).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Delete permanently' }));
    expect(onConfirm).toHaveBeenCalledOnce();
  });

  it('blocks close and confirm actions while deletion is pending', async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    const onClose = vi.fn();
    renderWithI18n(
      <ConfirmationModal
        eyebrow="Permanent deletion"
        title="Delete?"
        description="Cannot be undone."
        confirmLabel="Delete permanently"
        cancelLabel="Cancel"
        pending
        onConfirm={onConfirm}
        onClose={onClose}
      />,
    );
    const buttons = screen.getAllByRole('button');
    expect(buttons.every((button) => button.hasAttribute('disabled'))).toBe(true);
    await user.keyboard('{Escape}');
    expect(onClose).not.toHaveBeenCalled();
    expect(onConfirm).not.toHaveBeenCalled();
  });
});
