// Host と、JSONL を直接書き換えるプログラム（以下、相手）が同じファイルを扱うときの約束。
// 値だけを扱う。行の追加・削除・移動も「行ごと・欄ごとの値」と見れば同じ規則に従う。
module outside {
  pure val KEYS = Set(1, 2)
  pure val MAX_BASES = 3

  type Values = int -> int
  type File = { ver: int, values: Values }

  type State = {
    file: File,
    // Host が最後に書いたか読んだものと同じか。実装では大きさ・時刻・inode で見分ける
    isKnown: bool,
    mem: File,
    // 最後に書き戻した後の編集
    journal: Values,
    // 書き戻したファイルの控え。新しいものだけ
    bases: List[File],
    // 最後に変えたのが相手である値
    byOther: Set[int],
    // conflicts/ に残した相手のファイル
    copies: Set[Values],
    // 相手の手元。ファイルより古いことがある
    held: File,
    nextValue: int,
    // 以下は検査専用
    // 相手が書き、自分では上書きしていない値
    written: Values,
    // Host が一度でも見せた相手の値
    shown: Set[(int, int)],
    // 人の最後の編集。相手がそれを見たうえで変えたら外す
    edited: Values,
  }

  var s: State
  var last: str

  pure def without(m: Values, gone: Set[int]): Values = m.keys().exclude(gone).mapBy(k => m.get(k))
  pure def lookup(m: Values, key: int): Set[int] = if (m.keys().contains(key)) Set(m.get(key)) else Set()
  pure def overlay(m: Values, over: Values): Values =
    m.keys().union(over.keys()).mapBy(k => if (over.keys().contains(k)) over.get(k) else m.get(k))

  pure def lastBase(x: State): File = x.bases[x.bases.length() - 1]
  // 相手が版を上げていたら、最後のファイルから作ったものとみなす
  pure def baseOf(x: State): Set[Values] =
    if (x.file.ver > lastBase(x).ver) Set(lastBase(x).values)
    else x.bases.select(b => b.ver == x.file.ver).foldl(Set(), (found, b) => found.union(Set(b.values)))

  pure def write(x: State, file: File): State = {
    pure val bases = x.bases.append(file)
    { ...x, file: file, isKnown: true, mem: file, journal: Map(),
      bases: if (bases.length() > MAX_BASES) bases.tail() else bases }
  }

  // ---------- Host ----------

  pure def edit(x: State, key: int): State = { ...x,
    mem: { ver: x.mem.ver + 1, values: x.mem.values.put(key, x.nextValue) },
    journal: x.journal.put(key, x.nextValue),
    byOther: x.byOther.exclude(Set(key)),
    edited: x.edited.put(key, x.nextValue),
    nextValue: x.nextValue + 1 }

  // 何から作られたか分からないファイルは、何を変えたのかも分からない
  pure def setAside(x: State): State =
    write({ ...x, copies: x.copies.union(Set(x.file.values)) }, { ...x.mem, ver: x.mem.ver + 1 })

  pure def merge(x: State, base: Values): State = {
    pure val theirs = x.file.values
    pure val ours = x.mem.values
    pure val news = KEYS.filter(k => theirs.get(k) != base.get(k) and theirs.get(k) != ours.get(k))
    pure val taken = news.filter(k => ours.get(k) == base.get(k) or x.byOther.contains(k))
    pure val values = KEYS.mapBy(k => if (taken.contains(k)) theirs.get(k) else ours.get(k))
    write({ ...x,
      byOther: x.byOther.union(taken),
      copies: if (news == taken) x.copies else x.copies.union(Set(theirs)),
      shown: x.shown.union(KEYS.map(k => (k, values.get(k)))),
      edited: without(x.edited, taken.filter(k => lookup(x.edited, k) == Set(base.get(k)))),
    }, { ver: x.mem.ver + 1, values: values })
  }

  pure def takeIn(x: State): State =
    if (baseOf(x) == Set()) setAside(x) else merge(x, baseOf(x).fold(Map(), (_, base) => base))

  // 開いたファイルが控えの代わりになる。Journal が上書きする相手の値は、見分けられないので写しを残す
  pure def reopen(x: State): State = {
    pure val values = overlay(x.file.values, x.journal)
    pure val isMixed = not(x.isKnown) and x.journal != Map()
    { ...x,
      isKnown: true, mem: { ver: x.mem.ver, values: values }, bases: List(x.file), byOther: Set(),
      copies: if (isMixed) x.copies.union(Set(x.file.values)) else x.copies,
      shown: x.shown.union(KEYS.map(k => (k, values.get(k)))),
      edited: x.edited.keys().filter(k => values.get(k) == x.edited.get(k)).mapBy(k => x.edited.get(k)) }
  }

  // ---------- 相手 ----------

  pure def change(x: State, key: int): State = {
    pure val held = { ...x.held, values: x.held.values.put(key, x.nextValue) }
    { ...x, held: held, file: held, isKnown: false, written: x.written.put(key, x.nextValue),
      nextValue: x.nextValue + 1 }
  }

  // ---------- 遷移 ----------

  action become(x: State, name: str): bool = all { s' = x, last' = name }

  action init = {
    val file = { ver: 0, values: KEYS.mapBy(_ => 0) }
    become({
      file: file, isKnown: true, mem: file, journal: Map(), bases: List(file), byOther: Set(), copies: Set(),
      held: file, nextValue: 1, written: Map(), shown: Set(), edited: Map() }, "init")
  }

  action person(key: int): bool = become(edit(s, key), "person")
  // ファイルが知らないものになっていたら書かず、先に取り込む
  action writeBack = all { s.isKnown, s.journal != Map(), become(write(s, s.mem), "writeBack") }
  action look = all { not(s.isKnown), become(takeIn(s), "look") }
  action read = become({ ...s, held: s.file }, "read")
  action other(key: int): bool = become(change(s, key), "other")
  // Host が見ていない間に古い内容で上書きされると、Host には気づく手がかりがない。だから最後の版に限る
  action crash = all { s.file.ver == lastBase(s).ver, become(reopen(s), "crash") }

  action step = {
    nondet key = KEYS.oneOf()
    any { person(key), writeBack, look, read, other(key), crash }
  }

  // ---------- 不変条件 ----------

  invariant editsStay = s.edited.keys().forall(k => s.mem.values.get(k) == s.edited.get(k))
  invariant nothingIsOverwrittenUnseen = s.written.keys().forall(k => or {
    not(s.isKnown) and s.file.values.get(k) == s.written.get(k),
    s.shown.contains((k, s.written.get(k))),
    s.copies.exists(copy => copy.get(k) == s.written.get(k)),
  })
  invariant filesFollowTheHost = s.isKnown implies overlay(s.file.values, s.journal) == s.mem.values
  invariant versionsAreUnique =
    s.bases.indices().forall(i => i == 0 or s.bases[i - 1].ver < s.bases[i].ver)

  observation mergedAnOlderCopy = last == "look" and s.copies == Set() and s.held.ver + 2 < s.file.ver
  observation keptACopy = s.copies != Set()

  // ---------- テスト ----------

  val safe = and { editsStay, nothingIsOverwrittenUnseen, filesFollowTheHost, versionsAreUnique }

  run changesOfBothAreMergedTest =
    init.then(person(1)).then(other(2)).then(writeBack.fail())
  run mergedValuesTest =
    init.then(person(1)).then(other(2)).then(look)
      .expect(safe and s.mem.values == Map(1 -> 1, 2 -> 2) and s.copies == Set())
  run conflictKeepsTheEditAndACopyTest =
    init.then(person(1)).then(other(1)).then(look)
      .expect(safe and s.mem.values.get(1) == 1 and s.copies == Set(Map(1 -> 2, 2 -> 0)))
  run olderCopyDoesNotUndoWrittenEditsTest =
    init.then(person(1)).then(writeBack).then(other(2)).then(look)
      .expect(safe and s.mem.values == Map(1 -> 1, 2 -> 2) and s.copies == Set())
  run theOtherMayGoOnWithItsCopyTest =
    init.then(other(1)).then(look).then(other(1)).then(look)
      .expect(safe and s.mem.values.get(1) == 2 and s.copies == Set())
  run unknownCopyIsSetAsideTest =
    init.then(3.reps(_ => person(1).then(writeBack))).then(other(2)).then(look)
      .expect(safe and s.mem.values == Map(1 -> 3, 2 -> 0) and s.copies.size() == 1)
  run crashBeforeTheLookTest =
    init.then(person(1)).then(other(1)).then(crash)
      .expect(safe and s.mem.values.get(1) == 1 and s.copies.size() == 1)
}
