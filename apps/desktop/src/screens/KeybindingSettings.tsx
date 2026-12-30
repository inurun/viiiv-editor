import { useValue } from "@viiiv/client";
import { englishOf, useWords, type Text, type Words } from "@viiiv/i18n";
import { useState, type KeyboardEvent } from "react";

import { useAction } from "../action";
import { problemOf, type Binding } from "../commands/commands";
import { dispatcher } from "../commands/dispatcher";
import { ipc } from "../ipc";
import { keysOf, showKeys } from "../keys";
import { Button } from "../ui/Button";
import { Confirm } from "../ui/Dialog";
import { TextField } from "../ui/Field";
import { EmptyState, ErrorText } from "../ui/Notice";

const sourceOf = (t: Words, { command }: Binding) => t.say(command.source ?? t.keys.core);

// Every word has to be somewhere, so `redo z` and `⌘z` both find something.
function isAbout(t: Words, binding: Binding, query: string) {
  const { command, keys } = binding;
  const written = keys.flatMap((it) => [
    it,
    it.replace("Mod", "Cmd"),
    it.replace("Mod", "Ctrl"),
    showKeys(it),
  ]);
  const text = [t.say(command.title), sourceOf(t, binding), command.id, ...written]
    .join(" ")
    .toLowerCase();
  return query
    .toLowerCase()
    .split(/\s+/)
    .every((word) => text.includes(word));
}

// The keys of every command. They belong to this PC, whichever Project or Host is open.
export function KeybindingSettings({ isReadOnly }: { isReadOnly: boolean }) {
  const t = useWords();
  const { bindings } = useValue(dispatcher.resolved);
  const [query, setQuery] = useState("");
  const change = useAction();
  const found = bindings.filter((binding) => isAbout(t, binding, query.trim()));
  const sources = [...new Set(found.map((binding) => sourceOf(t, binding)))];
  return (
    <section aria-label={t.keys.title}>
      <div className="title">
        <h2 className="grow">{t.keys.title}</h2>
        {!isReadOnly && bindings.some(({ isChosen }) => isChosen) && (
          <Confirm
            isBusy={change.isPending}
            label={t.keys.resetAll}
            note={t.keys.resetAllNote}
            run={() => change.mutate(ipc.resetAllKeys)}
          />
        )}
      </div>
      <p className="note">{isReadOnly ? t.keys.readOnlyNote : t.keys.note}</p>
      <TextField
        isLabelHidden
        label={t.keys.search}
        onValueChange={setQuery}
        placeholder={t.keys.searchHint}
        type="search"
        value={query}
      />
      <ErrorText error={change.error} />
      {found.length === 0 && <EmptyState title={t.nothingFound} />}
      {sources.map((source) => (
        <section aria-label={source} key={source}>
          <h3>{source}</h3>
          <ul className="box keybindings">
            {found
              .filter((binding) => sourceOf(t, binding) === source)
              .map((binding) => (
                <Row
                  binding={binding}
                  choose={(keys) => change.mutate(() => ipc.chooseKeys(binding.command.id, keys))}
                  isReadOnly={isReadOnly}
                  key={binding.command.id}
                  reset={() => change.mutate(() => ipc.resetKeys(binding.command.id))}
                />
              ))}
          </ul>
        </section>
      ))}
    </section>
  );
}

function Row({
  binding,
  isReadOnly,
  choose,
  reset,
}: {
  binding: Binding;
  isReadOnly: boolean;
  choose: (keys: string | null) => void;
  reset: () => void;
}) {
  const t = useWords();
  const { command, keys, isChosen, rivals } = binding;
  const title = t.say(command.title);
  const [isRecording, setIsRecording] = useState(false);
  const [problem, setProblem] = useState<{ keys: string; reason: Text } | null>(null);
  const shown = keys.map((it) => showKeys(it)).join(" / ") || t.none;

  function stop() {
    setIsRecording(false);
    setProblem(null);
  }

  function record(event: KeyboardEvent) {
    // The keys must do nothing else, neither here nor in the app.
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") {
      stop();
      return;
    }
    const pressed = keysOf(event.nativeEvent);
    if (pressed === null) return;
    const reason = problemOf(pressed, command);
    if (reason !== "") {
      setProblem({ keys: showKeys(pressed), reason });
      return;
    }
    stop();
    choose(pressed);
  }

  return (
    <li aria-label={title}>
      <div className="grow">
        <span>{title}</span>
        {command.description && <p className="note">{t.say(command.description)}</p>}
        {command.off && <p className="note">{t.say(command.off)}</p>}
        {rivals.map(({ keys: shared, name, isStronger }) => (
          <p className="conflict" key={`${shared} ${englishOf(name)}`} role="status">
            {isStronger
              ? t.keys.taken(showKeys(shared), t.say(name))
              : t.keys.shared(showKeys(shared), t.say(name))}
          </p>
        ))}
        {problem && <p role="alert">{t.keys.problem(problem.keys, t.say(problem.reason))}</p>}
      </div>
      {isReadOnly ? (
        <kbd>{shown}</kbd>
      ) : (
        <>
          <Button
            aria-label={isRecording ? t.keys.pressFor(title) : t.keys.changeOf(title, shown)}
            aria-pressed={isRecording}
            className="keys"
            onBlur={stop}
            onClick={() => setIsRecording(true)}
            {...(isRecording && { onKeyDown: record })}
          >
            {isRecording ? t.keys.press : <kbd>{shown}</kbd>}
          </Button>
          <Button
            aria-label={t.keys.clearOf(title)}
            disabled={keys.length === 0}
            look="quiet"
            onClick={() => choose(null)}
          >
            {t.keys.clear}
          </Button>
          <Button
            aria-label={t.keys.resetOf(title)}
            disabled={!isChosen}
            look="quiet"
            onClick={reset}
          >
            {t.keys.reset}
          </Button>
        </>
      )}
    </li>
  );
}
