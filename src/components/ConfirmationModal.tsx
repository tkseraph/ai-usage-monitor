import { useEffect, useRef } from 'react';
import { AlertTriangle, Trash2, X } from 'lucide-react';

export function ConfirmationModal({
  eyebrow,
  title,
  description,
  subject,
  confirmLabel,
  cancelLabel,
  pending,
  onConfirm,
  onClose,
}: {
  eyebrow: string;
  title: string;
  description: string;
  subject?: string;
  confirmLabel: string;
  cancelLabel: string;
  pending: boolean;
  onConfirm: () => void;
  onClose: () => void;
}) {
  const cancelRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    cancelRef.current?.focus();
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && !pending) onClose();
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [onClose, pending]);

  return (
    <div className="modal-backdrop" role="presentation" onMouseDown={(event) => {
      if (event.target === event.currentTarget && !pending) onClose();
    }}>
      <section className="modal confirmation-modal" role="alertdialog" aria-modal="true" aria-labelledby="confirmation-title" aria-describedby="confirmation-description">
        <header className="modal__header">
          <div><span className="eyebrow">{eyebrow}</span><h2 id="confirmation-title">{title}</h2></div>
          <button className="icon-button" onClick={onClose} disabled={pending} aria-label={cancelLabel}><X size={19} /></button>
        </header>
        <div className="modal__body confirmation-modal__body">
          <div className="confirmation-modal__warning"><AlertTriangle size={21} /><p id="confirmation-description">{description}</p></div>
          {subject && <div className="confirmation-modal__subject"><Trash2 size={17} /><strong>{subject}</strong></div>}
        </div>
        <footer className="modal__footer confirmation-modal__footer">
          <button ref={cancelRef} className="button button--secondary" onClick={onClose} disabled={pending}>{cancelLabel}</button>
          <button className="button button--danger" onClick={onConfirm} disabled={pending}>{pending ? <span className="spinner spinner--tiny" /> : <Trash2 size={16} />}{confirmLabel}</button>
        </footer>
      </section>
    </div>
  );
}
