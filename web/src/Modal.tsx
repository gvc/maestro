import { useEffect, useRef, useState, type ReactNode, type SubmitEvent } from 'react';

interface ModalProps {
  title: string;
  onClose: () => void;
  /** The user has typed something that a close loses. */
  dirty?: boolean;
  children: ReactNode;
}

/** A dialog over the page. Esc closes it, at the second press when that loses text. */
export function Modal({ title, onClose, dirty = false, children }: ModalProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const [warned, setWarned] = useState(false);
  useEffect(() => {
    const dialog = ref.current!;
    if (!dialog.open) dialog.showModal();
    dialog.querySelector<HTMLElement>('[data-focus]')?.focus();
  }, []);
  return (
    <dialog
      ref={ref}
      aria-labelledby="dialog-title"
      onCancel={(e) => {
        if (e.target !== ref.current) return;
        // The close event comes a frame later, and the page has no keys until then.
        e.preventDefault();
        if (dirty && !warned) setWarned(true);
        else onClose();
      }}
      onClose={(e) => e.target === ref.current && onClose()}
    >
      <h2 id="dialog-title">{title}</h2>
      {children}
      {warned && dirty && <p className="notice">Press esc again to lose your changes.</p>}
    </dialog>
  );
}

interface AskProps {
  question: string;
  yes: string;
  onYes: () => void;
  onClose: () => void;
}

/** A yes or no question. As in the TUI, only y answers yes: enter cancels, and so does any other
 * letter. */
export function Ask({ question, yes, onYes, onClose }: AskProps) {
  const answer = () => {
    onClose();
    onYes();
  };
  return (
    <Modal title={question} onClose={onClose}>
      <div
        className="buttons"
        onKeyDown={(e) => {
          if (e.ctrlKey || e.metaKey || e.altKey || e.key.length !== 1 || e.key === ' ') return;
          e.preventDefault();
          if (e.key === 'y') answer();
          else onClose();
        }}
      >
        <button type="button" className="primary" onClick={answer}>
          {yes} <kbd>y</kbd>
        </button>
        <button type="button" onClick={onClose} data-focus>
          Cancel <kbd>n</kbd>
        </button>
      </div>
    </Modal>
  );
}

interface FormProps {
  title: string;
  save: string;
  dirty: boolean;
  /** Sends the form. The form stays open with the error when it throws. */
  onSave: () => Promise<void>;
  /** Another way to send the form, with a button of its own and ctrl+enter. */
  second?: { save: string; onSave: () => Promise<void> };
  onClose: () => void;
  /** What follows the error of the last save. */
  onError?: ReactNode;
  children: ReactNode;
}

export function FormModal(props: FormProps) {
  const { title, save, dirty, onSave, second, onClose, onError, children } = props;
  const [error, setError] = useState('');
  const [saving, setSaving] = useState(false);
  const secondButton = useRef<HTMLButtonElement>(null);
  const submit = async (e: SubmitEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (saving) return;
    const bySecond = second && e.nativeEvent.submitter === secondButton.current;
    const send = bySecond ? second.onSave : onSave;
    setSaving(true);
    setError('');
    try {
      await send();
      onClose();
    } catch (err) {
      setError((err as Error).message);
      setSaving(false);
    }
  };
  return (
    <Modal title={title} onClose={onClose} dirty={dirty}>
      <form
        onSubmit={submit}
        onKeyDown={(e) => {
          if (e.key !== 'Enter' || !(e.metaKey || e.ctrlKey)) return;
          e.currentTarget.requestSubmit((e.ctrlKey && secondButton.current) || undefined);
        }}
      >
        {children}
        {error && (
          <div className="error" role="alert">
            <p>{error}</p>
            {onError}
          </div>
        )}
        <div className="buttons">
          <button type="submit" className="primary" disabled={saving}>
            {saving ? 'Saving…' : save}
          </button>
          {second && (
            <button ref={secondButton} type="submit" disabled={saving}>
              {second.save}
            </button>
          )}
          <button type="button" onClick={onClose}>
            Cancel
          </button>
        </div>
      </form>
    </Modal>
  );
}
