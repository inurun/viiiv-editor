module storage {
  pure val NAMESPACES = Set("a", "b")
  pure val LOADED_AT_START = Set("a")
  pure val MAX_ID = 4
  // Ext は行のほかに Script にも付く。Script を指す ID で、行の ID には使わない
  pure val SCRIPT = 0

  // ---------- 型 ----------

  // expected は検査専用。遷移の判断には使わない
  type Cell = Inline(int) | Packed({ gen: int, offset: int, expected: int })
  type Row = { id: int, text: int, time: int }
  type InsertedRow = { id: int, after: int, text: int, time: int }
  // (欄, 行 ID)。欄は "row"（行の存在）・"place"（行の位置）・"text"・"time"・名前空間名のいずれか
  type Key = (str, int)
  type Op =
    | Insert(InsertedRow)
    | Delete(int)
    // after の行の直後へ移す。0 なら先頭
    | Move({ id: int, after: int })
    | SetText({ id: int, text: int })
    | SetTime({ id: int, time: int })
    | SetExt({ ns: str, id: int, cell: Cell })
    | UnsetExt({ ns: str, id: int })

  type JournalEntry = { ver: int, ops: List[Op] }
  type NsFile = { ver: int, gen: int, cells: int -> Cell }
  type Packs = str -> (int -> List[int])
  type Disk = {
    script: { ver: int, rows: List[Row] },
    ns: str -> NsFile,
    packs: Packs,
    journal: List[JournalEntry],
  }

  type Memory = {
    ver: int,
    rows: List[Row],
    loaded: Set[str],
    ext: str -> (int -> Cell),
    lastTouch: Key -> int,
  }

  type Change =
    | Inserted(InsertedRow)
    | Deleted(InsertedRow)
    | Moved({ id: int, before: int, after: int })
    | TextChanged({ id: int, before: int, after: int })
    | TimeChanged({ id: int, before: int, after: int })
    | ExtChanged({ ns: str, id: int, before: Set[Cell], after: Set[Cell] })
  type HistoryEntry = {
    change: Change,
    touchBefore: Key -> int,
    touchAfter: Key -> int,
    // 検査専用
    ver: int,
    rowExt: Set[(str, int)],
  }

  type WriteBack = {
    active: bool,
    ver: int,
    scriptPending: bool,
    rows: List[Row],
    ns: str -> { pending: bool, packed: bool, cells: int -> Cell },
  }
  type Compaction = {
    active: bool,
    packWritten: bool,
    ns: str,
    moved: int -> int,
    pack: List[int],
    file: NsFile,
    keep: Set[int],
  }

  type Content = { rows: List[Row], ext: Key -> int }
  type State = {
    disk: Disk,
    mem: Memory,
    undo: List[HistoryEntry],
    redo: List[HistoryEntry],
    writeBack: WriteBack,
    compaction: Compaction,
    nextId: int,
    nextValue: int,
    // 検査専用
    committed: Content,
    foreignTouch: Key -> int,
    wronglySkipped: bool,
    wronglyMoved: bool,
  }

  var s: State
  var last: str

  // ---------- 行と Ext ----------

  pure def without(m: int -> a, id: int): int -> a = m.keys().exclude(Set(id)).mapBy(k => m.get(k))
  pure def restrict(m: int -> a, ids: Set[int]): int -> a = m.keys().intersect(ids).mapBy(k => m.get(k))
  pure def lookup(m: int -> a, id: int): Set[a] = if (m.keys().contains(id)) Set(m.get(id)) else Set()

  pure def idsOf(rows: List[Row]): Set[int] = rows.foldl(Set(), (ids, r) => ids.union(Set(r.id)))
  pure def holdersOf(rows: List[Row]): Set[int] = idsOf(rows).union(Set(SCRIPT))
  pure def rowOf(rows: List[Row], id: int): Row = rows.select(r => r.id == id).head()
  pure def textOf(rows: List[Row], id: int): int = rowOf(rows, id).text
  pure def timeOf(rows: List[Row], id: int): int = rowOf(rows, id).time
  pure def previousOf(rows: List[Row], id: int): int =
    rows.foldl({ prev: 0, found: 0 }, (acc, r) =>
      { prev: r.id, found: if (r.id == id) acc.prev else acc.found }).found

  pure def insertRow(rows: List[Row], after: int, row: Row): List[Row] =
    if (not(idsOf(rows).contains(after))) List(row).concat(rows)
    else rows.foldl(List(), (acc, r) => if (r.id == after) acc.append(r).append(row) else acc.append(r))
  pure def deleteRow(rows: List[Row], id: int): List[Row] = rows.select(r => r.id != id)
  pure def placeRow(rows: List[Row], id: int, after: int): List[Row] =
    insertRow(deleteRow(rows, id), after, rowOf(rows, id))
  pure def replaceText(rows: List[Row], id: int, text: int): List[Row] =
    rows.foldl(List(), (acc, r) => acc.append(if (r.id == id) { ...r, text: text } else r))
  pure def replaceTime(rows: List[Row], id: int, time: int): List[Row] =
    rows.foldl(List(), (acc, r) => acc.append(if (r.id == id) { ...r, time: time } else r))

  pure def isPacked(cell: Cell): bool = match cell {
    | Inline(_) => false
    | Packed(_) => true
  }
  pure def expectedValue(cell: Cell): int = match cell {
    | Inline(v) => v
    | Packed(p) => p.expected
  }
  pure val DANGLING = -1
  pure def read(packs: Packs, ns: str, cell: Cell): int = match cell {
    | Inline(v) => v
    | Packed(p) =>
        if (not(packs.get(ns).keys().contains(p.gen))) DANGLING
        else if (p.offset >= packs.get(ns).get(p.gen).length()) DANGLING
        else packs.get(ns).get(p.gen)[p.offset]
  }

  // ---------- Op の適用 ----------

  pure def applyToRows(rows: List[Row], op: Op): List[Row] = match op {
    | Insert(i) => insertRow(rows, i.after, { id: i.id, text: i.text, time: i.time })
    | Delete(id) => deleteRow(rows, id)
    | Move(m) => placeRow(rows, m.id, m.after)
    | SetText(t) => replaceText(rows, t.id, t.text)
    | SetTime(t) => replaceTime(rows, t.id, t.time)
    | SetExt(_) => rows
    | UnsetExt(_) => rows
  }
  // 行の削除では Ext を消さない。回収するのは掃除だけ
  pure def applyToCells(cells: int -> Cell, ns: str, op: Op): int -> Cell = match op {
    | SetExt(e) => if (e.ns == ns) cells.put(e.id, e.cell) else cells
    | UnsetExt(e) => if (e.ns == ns) without(cells, e.id) else cells
    | Insert(_) => cells
    | Delete(_) => cells
    | Move(_) => cells
    | SetText(_) => cells
    | SetTime(_) => cells
  }
  // 対象のファイル。"" は script.jsonl
  pure def fileOf(op: Op): str = match op {
    | SetExt(e) => e.ns
    | UnsetExt(e) => e.ns
    | Insert(_) => ""
    | Delete(_) => ""
    | Move(_) => ""
    | SetText(_) => ""
    | SetTime(_) => ""
  }

  // ---------- Journal の再生 ----------

  pure def opsAfter(d: Disk, ver: int): List[Op] =
    d.journal.foldl(List(), (ops, e) => if (e.ver > ver) ops.concat(e.ops) else ops)
  pure def recoverRows(d: Disk): List[Row] =
    opsAfter(d, d.script.ver).foldl(d.script.rows, (rows, op) => applyToRows(rows, op))
  pure def recoverCells(d: Disk, ns: str): int -> Cell =
    opsAfter(d, d.ns.get(ns).ver).foldl(d.ns.get(ns).cells, (cells, op) => applyToCells(cells, ns, op))
  pure def recoverVersion(d: Disk): int = {
    pure val files = NAMESPACES.map(ns => d.ns.get(ns).ver).union(Set(d.script.ver))
    pure val journal = d.journal.foldl(Set(), (vers, e) => vers.union(Set(e.ver)))
    files.union(journal).fold(0, (a, b) => if (b > a) b else a)
  }

  pure def isUnwritten(d: Disk, file: str): bool = {
    pure val ver = if (file == "") d.script.ver else d.ns.get(file).ver
    opsAfter(d, ver).select(op => fileOf(op) == file).length() > 0
  }

  pure def cellsOf(x: State, ns: str): int -> Cell =
    if (x.mem.loaded.contains(ns)) x.mem.ext.get(ns) else recoverCells(x.disk, ns)

  pure def contentOf(packs: Packs, rows: List[Row], ext: str -> (int -> Cell)): Content = {
    pure val present = tuples(NAMESPACES, holdersOf(rows)).filter(k => ext.get(k._1).keys().contains(k._2))
    { rows: rows, ext: present.mapBy(k => read(packs, k._1, ext.get(k._1).get(k._2))) }
  }

  // ---------- Commit ----------

  // Journal は単独で再生できるように、Pack の位置ではなく値を持つ
  pure def selfContained(d: Disk, op: Op): Op = match op {
    | SetExt(e) => SetExt({ ...e, cell: Inline(read(d.packs, e.ns, e.cell)) })
    | UnsetExt(e) => UnsetExt(e)
    | Insert(i) => Insert(i)
    | Delete(id) => Delete(id)
    | Move(m) => Move(m)
    | SetText(t) => SetText(t)
    | SetTime(t) => SetTime(t)
  }
  // 移動は、ほかの行の並びと内容を変えず、移した行を指定した行の直後に置く
  pure def misplaces(before: List[Row], after: List[Row], op: Op): bool = match op {
    | Move(m) => or {
        deleteRow(after, m.id) != deleteRow(before, m.id),
        rowOf(after, m.id) != rowOf(before, m.id),
        previousOf(after, m.id) != m.after,
      }
    | Insert(_) => false
    | Delete(_) => false
    | SetText(_) => false
    | SetTime(_) => false
    | SetExt(_) => false
    | UnsetExt(_) => false
  }
  pure def commit(x: State, ops: List[Op], lastTouch: Key -> int, committed: Content): State = {
    pure val ver = x.mem.ver + 1
    pure val entry = { ver: ver, ops: ops.foldl(List(), (acc, op) => acc.append(selfContained(x.disk, op))) }
    pure val rows = ops.foldl(x.mem.rows, (rows, op) => applyToRows(rows, op))
    { ...x,
      disk: { ...x.disk, journal: x.disk.journal.append(entry) },
      mem: { ...x.mem,
        ver: ver,
        rows: rows,
        ext: NAMESPACES.mapBy(ns =>
          if (x.mem.loaded.contains(ns)) ops.foldl(x.mem.ext.get(ns), (cells, op) => applyToCells(cells, ns, op))
          else Map()),
        lastTouch: lastTouch },
      wronglyMoved: x.wronglyMoved or ops.select(op => misplaces(x.mem.rows, rows, op)).length() > 0,
      committed: committed }
  }

  // ---------- 編集 ----------

  pure def rowKeys(id: int): Set[Key] = tuples(NAMESPACES.union(Set("row", "place", "text", "time")), Set(id))
  pure def stamp(touch: Key -> int, touched: Set[Key], ver: int): Key -> int =
    touched.fold(touch, (acc, k) => acc.put(k, ver))
  pure def pick(touch: Key -> int, touched: Set[Key]): Key -> int = touched.mapBy(k => touch.get(k))
  pure def rowExtOf(c: Content, id: int): Set[(str, int)] =
    c.ext.keys().filter(k => k._2 == id).map(k => (k._1, c.ext.get(k)))

  pure def contentInsert(c: Content, after: int, row: Row, ext: Set[(str, int)]): Content =
    { rows: insertRow(c.rows, after, row), ext: ext.fold(c.ext, (acc, e) => acc.put((e._1, row.id), e._2)) }
  pure def contentDelete(c: Content, id: int): Content =
    { rows: deleteRow(c.rows, id), ext: c.ext.keys().filter(k => k._2 != id).mapBy(k => c.ext.get(k)) }
  pure def contentSetExt(c: Content, key: Key, values: Set[int]): Content = {
    pure val rest = c.ext.keys().exclude(Set(key)).mapBy(k => c.ext.get(k))
    { ...c, ext: values.fold(rest, (acc, v) => acc.put(key, v)) }
  }

  // mine でない編集は、ほかの人の編集。自動処理は人の値を上書きせず Undo も妨げないので、ここでは扱わない
  // scope は Undo が衝突を調べる範囲、touched は実際に触れた欄
  pure def edit(x: State, ops: List[Op], change: Change, scope: Set[Key], touched: Set[Key],
                rowExt: Set[(str, int)], committed: Content, mine: bool): State = {
    pure val y = commit(x, ops, stamp(x.mem.lastTouch, touched, x.mem.ver + 1), committed)
    pure val entry = {
      change: change, touchBefore: pick(x.mem.lastTouch, scope), touchAfter: pick(y.mem.lastTouch, scope),
      ver: y.mem.ver, rowExt: rowExt }
    if (mine) { ...y, undo: y.undo.append(entry), redo: List() }
    else { ...y, foreignTouch: stamp(y.foreignTouch, touched, y.mem.ver) }
  }

  pure def insertNew(x: State, after: int): State = {
    pure val row = { id: x.nextId, text: x.nextValue, time: 0 }
    pure val i = { id: row.id, after: after, text: row.text, time: row.time }
    edit({ ...x, nextId: x.nextId + 1, nextValue: x.nextValue + 1 }, List(Insert(i)), Inserted(i),
      rowKeys(row.id), Set(("row", row.id)), Set(), contentInsert(x.committed, after, row, Set()), true)
  }
  pure def duplicateRow(x: State, source: int): State = {
    pure val row = { ...rowOf(x.mem.rows, source), id: x.nextId }
    pure val i = { id: row.id, after: source, text: row.text, time: row.time }
    pure val extOps = NAMESPACES.fold(List(), (ops, ns) =>
      lookup(cellsOf(x, ns), source).fold(ops, (acc, cell) => acc.append(SetExt({ ns: ns, id: row.id, cell: cell }))))
    pure val ext = rowExtOf(x.committed, source)
    edit({ ...x, nextId: x.nextId + 1 }, List(Insert(i)).concat(extOps), Inserted(i),
      rowKeys(row.id), Set(("row", row.id)), ext, contentInsert(x.committed, source, row, ext), true)
  }
  pure def changeText(x: State, id: int, mine: bool): State = {
    pure val key = Set(("text", id))
    edit({ ...x, nextValue: x.nextValue + 1 }, List(SetText({ id: id, text: x.nextValue })),
      TextChanged({ id: id, before: textOf(x.mem.rows, id), after: x.nextValue }),
      key, key, Set(), { ...x.committed, rows: replaceText(x.committed.rows, id, x.nextValue) }, mine)
  }
  pure def changeTime(x: State, id: int, mine: bool): State = {
    pure val key = Set(("time", id))
    edit({ ...x, nextValue: x.nextValue + 1 }, List(SetTime({ id: id, time: x.nextValue })),
      TimeChanged({ id: id, before: timeOf(x.mem.rows, id), after: x.nextValue }),
      key, key, Set(), { ...x.committed, rows: replaceTime(x.committed.rows, id, x.nextValue) }, mine)
  }
  pure def changeExt(x: State, ns: str, id: int, mine: bool): State = {
    pure val cell = Inline(x.nextValue)
    pure val key = Set((ns, id))
    edit({ ...x, nextValue: x.nextValue + 1 }, List(SetExt({ ns: ns, id: id, cell: cell })),
      ExtChanged({ ns: ns, id: id, before: lookup(x.mem.ext.get(ns), id), after: Set(cell) }),
      key, key, Set(), contentSetExt(x.committed, (ns, id), Set(x.nextValue)), mine)
  }
  pure def moveRow(x: State, id: int, after: int, mine: bool): State = {
    pure val key = Set(("place", id))
    edit(x, List(Move({ id: id, after: after })), Moved({ id: id, before: previousOf(x.mem.rows, id), after: after }),
      key, key, Set(), { ...x.committed, rows: placeRow(x.committed.rows, id, after) }, mine)
  }
  pure def removeRow(x: State, id: int, mine: bool): State =
    edit(x, List(Delete(id)),
      Deleted({ id: id, after: previousOf(x.mem.rows, id), text: textOf(x.mem.rows, id), time: timeOf(x.mem.rows, id) }),
      rowKeys(id), Set(("row", id)), rowExtOf(x.committed, id), contentDelete(x.committed, id), mine)

  // ---------- Undo・Redo ----------

  pure def inverse(change: Change): Change = match change {
    | Inserted(r) => Deleted(r)
    | Deleted(r) => Inserted(r)
    | Moved(m) => Moved({ ...m, before: m.after, after: m.before })
    | TextChanged(t) => TextChanged({ ...t, before: t.after, after: t.before })
    | TimeChanged(t) => TimeChanged({ ...t, before: t.after, after: t.before })
    | ExtChanged(e) => ExtChanged({ ...e, before: e.after, after: e.before })
  }
  pure def rowIdOf(change: Change): int = match change {
    | Inserted(r) => r.id
    | Deleted(r) => r.id
    | Moved(m) => m.id
    | TextChanged(t) => t.id
    | TimeChanged(t) => t.id
    | ExtChanged(e) => e.id
  }
  pure def needsRow(change: Change): bool = match change {
    | Inserted(_) => false
    | Deleted(_) => true
    | Moved(_) => true
    | TextChanged(_) => true
    | TimeChanged(_) => true
    | ExtChanged(_) => true
  }
  // ほかの人の編集で前後の行は変わりうる。戻る先の目印の行が消えていれば、今の位置のままにする
  pure def located(rows: List[Row], change: Change): Change = match change {
    | Moved(m) => {
        pure val current = previousOf(rows, m.id)
        Moved({ ...m, before: current, after: if (holdersOf(rows).contains(m.after)) m.after else current })
      }
    | Inserted(r) => Inserted(r)
    | Deleted(r) => Deleted(r)
    | TextChanged(t) => TextChanged(t)
    | TimeChanged(t) => TimeChanged(t)
    | ExtChanged(e) => ExtChanged(e)
  }
  pure def opsOf(change: Change): List[Op] = match change {
    | Inserted(r) => List(Insert(r))
    | Deleted(r) => List(Delete(r.id))
    | Moved(m) => List(Move({ id: m.id, after: m.after }))
    | TextChanged(t) => List(SetText({ id: t.id, text: t.after }))
    | TimeChanged(t) => List(SetTime({ id: t.id, time: t.after }))
    | ExtChanged(e) =>
        if (e.after == Set()) List(UnsetExt({ ns: e.ns, id: e.id }))
        else e.after.fold(List(), (ops, cell) => ops.append(SetExt({ ns: e.ns, id: e.id, cell: cell })))
  }
  pure def contentAfter(c: Content, change: Change, rowExt: Set[(str, int)]): Content = match change {
    | Inserted(r) => contentInsert(c, r.after, { id: r.id, text: r.text, time: r.time }, rowExt)
    | Deleted(r) => contentDelete(c, r.id)
    | Moved(m) => { ...c, rows: placeRow(c.rows, m.id, m.after) }
    | TextChanged(t) => { ...c, rows: replaceText(c.rows, t.id, t.after) }
    | TimeChanged(t) => { ...c, rows: replaceTime(c.rows, t.id, t.after) }
    | ExtChanged(e) => contentSetExt(c, (e.ns, e.id), e.after.map(cell => expectedValue(cell)))
  }

  // 触れた変更の印も値と一緒に戻す。戻さないと連続した Undo が自分の Undo と衝突する
  pure def replay(x: State, wanted: Change, entry: HistoryEntry, expected: Key -> int, restore: Key -> int):
      { state: State, applied: bool, change: Change } = {
    pure val change = located(x.mem.rows, wanted)
    pure val id = rowIdOf(change)
    pure val scope = expected.keys()
    pure val applicable = and {
      pick(x.mem.lastTouch, scope) == expected,
      holdersOf(x.mem.rows).contains(id) == needsRow(change),
    }
    pure val foreign = scope.union(Set(("row", id))).exists(k => x.foreignTouch.get(k) > entry.ver)
    if (applicable) {
      pure val lastTouch = restore.keys().fold(x.mem.lastTouch, (acc, k) => acc.put(k, restore.get(k)))
      { state: commit(x, opsOf(change), lastTouch, contentAfter(x.committed, change, entry.rowExt)),
        applied: true, change: change }
    }
    else { state: { ...x, wronglySkipped: x.wronglySkipped or not(foreign) }, applied: false, change: change }
  }
  pure def top(entries: List[HistoryEntry]): HistoryEntry = entries[entries.length() - 1]
  pure def pop(entries: List[HistoryEntry]): List[HistoryEntry] = entries.slice(0, entries.length() - 1)
  pure def undoLast(x: State): State = {
    pure val e = top(x.undo)
    pure val r = replay({ ...x, undo: pop(x.undo) }, inverse(e.change), e, e.touchAfter, e.touchBefore)
    if (r.applied) { ...r.state, redo: x.redo.append({ ...e, ver: r.state.mem.ver, change: inverse(r.change) }) } else r.state
  }
  pure def redoLast(x: State): State = {
    pure val e = top(x.redo)
    pure val r = replay({ ...x, redo: pop(x.redo) }, e.change, e, e.touchBefore, e.touchAfter)
    if (r.applied) { ...r.state, undo: x.undo.append({ ...e, ver: r.state.mem.ver, change: r.change }) } else r.state
  }

  // ---------- 名前空間のロード ----------

  pure def loadNs(x: State, ns: str): State =
    { ...x, mem: { ...x.mem, loaded: x.mem.loaded.union(Set(ns)), ext: x.mem.ext.put(ns, recoverCells(x.disk, ns)) } }
  pure def unloadNs(x: State, ns: str): State =
    { ...x, mem: { ...x.mem, loaded: x.mem.loaded.exclude(Set(ns)), ext: x.mem.ext.put(ns, Map()) } }

  // ---------- 書き戻し：Pack へ追記 → jsonl を入れ替え → 全ファイルの後で Journal を切り詰め ----------

  pure val NO_WRITE_BACK: WriteBack = {
    active: false, ver: 0, scriptPending: false, rows: List(),
    ns: NAMESPACES.mapBy(_ => { pending: false, packed: false, cells: Map() }) }

  pure def beginWriteBack(x: State): State = { ...x, writeBack: {
    active: true,
    ver: x.mem.ver,
    scriptPending: isUnwritten(x.disk, ""),
    rows: x.mem.rows,
    ns: NAMESPACES.mapBy(ns => { pending: isUnwritten(x.disk, ns), packed: false, cells: cellsOf(x, ns) }) } }

  pure def appendToPack(x: State, ns: str): State = {
    pure val gen = x.disk.ns.get(ns).gen
    pure val w = x.writeBack.ns.get(ns)
    pure val result = range(SCRIPT, MAX_ID + 1).foldl({ pack: x.disk.packs.get(ns).get(gen), cells: w.cells }, (acc, id) =>
      lookup(acc.cells, id).filter(cell => not(isPacked(cell))).fold(acc, (a, cell) => {
        pack: a.pack.append(expectedValue(cell)),
        cells: a.cells.put(id, Packed({ gen: gen, offset: a.pack.length(), expected: expectedValue(cell) })) }))
    { ...x,
      disk: { ...x.disk, packs: x.disk.packs.put(ns, x.disk.packs.get(ns).put(gen, result.pack)) },
      writeBack: { ...x.writeBack, ns: x.writeBack.ns.put(ns, { ...w, packed: true, cells: result.cells }) } }
  }
  pure def swapNsFile(x: State, ns: str): State = {
    pure val written = x.writeBack.ns.get(ns)
    pure val mem = x.mem.ext.get(ns)
    pure val unchanged = mem.keys().filter(id =>
      lookup(written.cells, id).map(c => expectedValue(c)) == Set(expectedValue(mem.get(id))))
    { ...x,
      disk: { ...x.disk, ns: x.disk.ns.put(ns, { ...x.disk.ns.get(ns), ver: x.writeBack.ver, cells: written.cells }) },
      mem: { ...x.mem, ext: x.mem.ext.put(ns, unchanged.fold(mem, (acc, id) => acc.put(id, written.cells.get(id)))) },
      writeBack: { ...x.writeBack, ns: x.writeBack.ns.put(ns, { ...written, pending: false }) } }
  }
  pure def swapScript(x: State): State = { ...x,
    disk: { ...x.disk, script: { ver: x.writeBack.ver, rows: x.writeBack.rows } },
    writeBack: { ...x.writeBack, scriptPending: false } }
  pure def endWriteBack(x: State): State = { ...x,
    disk: { ...x.disk, journal: x.disk.journal.select(e => e.ver > x.writeBack.ver) },
    writeBack: NO_WRITE_BACK }

  // ---------- 掃除：次世代の Pack を書く → jsonl の入れ替えで切り替える ----------

  pure val NO_COMPACTION: Compaction = {
    active: false, packWritten: false, ns: "", moved: Map(), pack: List(),
    file: { ver: 0, gen: 0, cells: Map() }, keep: Set() }

  pure def historyIds(x: State): Set[int] =
    x.undo.concat(x.redo).foldl(Set(), (ids, e) => ids.union(Set(rowIdOf(e.change))))
  pure def historyCells(entries: List[HistoryEntry], ns: str): Set[Cell] =
    entries.foldl(Set(), (cells, e) => match e.change {
      | ExtChanged(c) => if (c.ns == ns) cells.union(c.before).union(c.after) else cells
      | Inserted(_) => cells
      | Deleted(_) => cells
      | Moved(_) => cells
      | TextChanged(_) => cells
      | TimeChanged(_) => cells
    })
  pure def neededIds(x: State): Set[int] = holdersOf(x.mem.rows).union(historyIds(x))

  pure def relocate(cell: Cell, moved: int -> int, gen: int): Cell = match cell {
    | Inline(v) => Inline(v)
    | Packed(p) =>
        if (p.gen + 1 == gen and moved.keys().contains(p.offset)) Packed({ ...p, gen: gen, offset: moved.get(p.offset) })
        else Packed(p)
  }
  pure def planCompaction(x: State, ns: str): Compaction = {
    pure val file = x.disk.ns.get(ns)
    pure val keep = neededIds(x)
    pure val cells = restrict(file.cells, keep)
    pure val memCells = restrict(x.mem.ext.get(ns), keep)
    pure val live = cells.keys().map(id => cells.get(id))
      .union(memCells.keys().map(id => memCells.get(id)))
      .union(historyCells(x.undo.concat(x.redo), ns))
    pure val offsets = live.map(cell => match cell {
      | Inline(_) => -1
      | Packed(p) => p.offset
    })
    pure val old = x.disk.packs.get(ns).get(file.gen)
    pure val packed = range(0, old.length()).foldl({ pack: List(), moved: Map() }, (acc, i) =>
      if (offsets.contains(i)) { pack: acc.pack.append(old[i]), moved: acc.moved.put(i, acc.pack.length()) } else acc)
    { active: true, packWritten: false, ns: ns, moved: packed.moved, pack: packed.pack, keep: keep,
      file: { ver: file.ver, gen: file.gen + 1,
              cells: cells.keys().mapBy(id => relocate(cells.get(id), packed.moved, file.gen + 1)) } }
  }
  pure def writeNextPack(x: State): State = { ...x,
    disk: { ...x.disk, packs: x.disk.packs.put(x.compaction.ns,
      x.disk.packs.get(x.compaction.ns).put(x.compaction.file.gen, x.compaction.pack)) },
    compaction: { ...x.compaction, packWritten: true } }
  pure def switchPack(x: State): State = {
    pure val c = x.compaction
    pure def move(cell: Cell): Cell = relocate(cell, c.moved, c.file.gen)
    pure def moveHistory(entries: List[HistoryEntry]): List[HistoryEntry] =
      entries.foldl(List(), (acc, e) => acc.append({ ...e, change: match e.change {
        | ExtChanged(d) =>
            if (d.ns == c.ns) ExtChanged({ ...d, before: d.before.map(b => move(b)), after: d.after.map(a => move(a)) })
            else ExtChanged(d)
        | Inserted(r) => Inserted(r)
        | Deleted(r) => Deleted(r)
        | Moved(m) => Moved(m)
        | TextChanged(t) => TextChanged(t)
        | TimeChanged(t) => TimeChanged(t)
      } }))
    // 掃除中に増えた行と履歴も残す
    pure val mem = restrict(x.mem.ext.get(c.ns), c.keep.union(neededIds(x)))
    { ...x,
      disk: { ...x.disk,
        ns: x.disk.ns.put(c.ns, c.file),
        packs: x.disk.packs.put(c.ns, Map(c.file.gen -> c.pack)) },
      mem: { ...x.mem, ext: x.mem.ext.put(c.ns, mem.keys().mapBy(id => move(mem.get(id)))) },
      undo: moveHistory(x.undo),
      redo: moveHistory(x.redo),
      compaction: NO_COMPACTION }
  }

  // ---------- 異常終了と復旧 ----------

  pure val UNTOUCHED: Key -> int = SCRIPT.to(MAX_ID).map(id => rowKeys(id)).flatten().mapBy(_ => 0)

  pure def restart(x: State): State = { ...x,
    disk: { ...x.disk, packs: NAMESPACES.mapBy(ns => restrict(x.disk.packs.get(ns), Set(x.disk.ns.get(ns).gen))) },
    mem: {
      ver: recoverVersion(x.disk),
      rows: recoverRows(x.disk),
      loaded: LOADED_AT_START,
      ext: NAMESPACES.mapBy(ns => if (LOADED_AT_START.contains(ns)) recoverCells(x.disk, ns) else Map()),
      lastTouch: UNTOUCHED },
    undo: List(), redo: List(), writeBack: NO_WRITE_BACK, compaction: NO_COMPACTION, foreignTouch: UNTOUCHED }

  // ---------- 遷移 ----------

  action become(x: State, name: str): bool = all { s' = x, last' = name }

  action init = {
    val rows = List({ id: 1, text: 1, time: 0 })
    val cells = Map(1 -> Packed({ gen: 0, offset: 0, expected: 2 }))
    become({
      disk: {
        script: { ver: 0, rows: rows },
        ns: NAMESPACES.mapBy(_ => { ver: 0, gen: 0, cells: cells }),
        packs: NAMESPACES.mapBy(_ => Map(0 -> List(2))),
        journal: List() },
      mem: {
        ver: 0, rows: rows, loaded: LOADED_AT_START,
        ext: NAMESPACES.mapBy(ns => if (LOADED_AT_START.contains(ns)) cells else Map()),
        lastTouch: UNTOUCHED },
      undo: List(), redo: List(), writeBack: NO_WRITE_BACK, compaction: NO_COMPACTION,
      nextId: 2, nextValue: 3,
      committed: { rows: rows, ext: tuples(NAMESPACES, Set(1)).mapBy(_ => 2) },
      foreignTouch: UNTOUCHED, wronglySkipped: false, wronglyMoved: false,
    }, "init")
  }

  def hasRow(id: int): bool = idsOf(s.mem.rows).contains(id)
  def isLoaded(ns: str): bool = s.mem.loaded.contains(ns)

  action insert(after: int): bool = all {
    s.nextId <= MAX_ID, after == 0 or hasRow(after), become(insertNew(s, after), "insert") }
  action duplicate(id: int): bool = all { s.nextId <= MAX_ID, hasRow(id), become(duplicateRow(s, id), "duplicate") }
  action setText(id: int, mine: bool): bool = all { hasRow(id), become(changeText(s, id, mine), "setText") }
  action setTime(id: int, mine: bool): bool = all { hasRow(id), become(changeTime(s, id, mine), "setTime") }
  action setExt(ns: str, id: int, mine: bool): bool = all {
    holdersOf(s.mem.rows).contains(id), isLoaded(ns), become(changeExt(s, ns, id, mine), "setExt") }
  action delete(id: int, mine: bool): bool = all { hasRow(id), become(removeRow(s, id, mine), "delete") }
  action move(id: int, after: int, mine: bool): bool = all {
    hasRow(id), id != after, after == 0 or hasRow(after), previousOf(s.mem.rows, id) != after,
    become(moveRow(s, id, after, mine), "move") }
  action undo = all { s.undo.length() > 0, become(undoLast(s), "undo") }
  action redo = all { s.redo.length() > 0, become(redoLast(s), "redo") }

  action load(ns: str): bool = all { not(isLoaded(ns)), become(loadNs(s, ns), "load") }
  action unload(ns: str): bool = all { isLoaded(ns), become(unloadNs(s, ns), "unload") }

  action startWriteBack = all {
    not(s.writeBack.active), not(s.compaction.active), s.disk.journal.length() > 0,
    become(beginWriteBack(s), "startWriteBack") }
  action writePack(ns: str): bool = all {
    s.writeBack.ns.get(ns).pending, not(s.writeBack.ns.get(ns).packed), become(appendToPack(s, ns), "writePack") }
  action writeNs(ns: str): bool = all {
    s.writeBack.ns.get(ns).pending, s.writeBack.ns.get(ns).packed, become(swapNsFile(s, ns), "writeNs") }
  action writeScript = all { s.writeBack.scriptPending, become(swapScript(s), "writeScript") }
  action finishWriteBack = all {
    s.writeBack.active, not(s.writeBack.scriptPending), NAMESPACES.forall(ns => not(s.writeBack.ns.get(ns).pending)),
    become(endWriteBack(s), "finishWriteBack") }

  action startCompaction(ns: str): bool = {
    val plan = planCompaction(s, ns)
    all {
      not(s.compaction.active), not(s.writeBack.active),
      plan.pack.length() < s.disk.packs.get(ns).get(s.disk.ns.get(ns).gen).length(),
      become({ ...s, compaction: plan }, "startCompaction"),
    }
  }
  action compactPack = all {
    s.compaction.active, not(s.compaction.packWritten), become(writeNextPack(s), "compactPack") }
  action finishCompaction = all {
    s.compaction.active, s.compaction.packWritten, become(switchPack(s), "finishCompaction") }

  action crash = become(restart(s), "crash")

  action step = {
    nondet id = 1.to(MAX_ID).oneOf()
    nondet after = 0.to(MAX_ID).oneOf()
    nondet holder = SCRIPT.to(MAX_ID).oneOf()
    nondet ns = NAMESPACES.oneOf()
    nondet mine = Set(true, false).oneOf()
    nondet luck = 1.to(8).oneOf()
    any {
      insert(id - 1), duplicate(id), setText(id, mine), setTime(id, mine), setExt(ns, holder, mine), delete(id, mine), move(id, after, mine), undo, redo,
      load(ns), unload(ns),
      startWriteBack, writePack(ns), writeNs(ns), writeScript, finishWriteBack,
      startCompaction(ns), compactPack, finishCompaction,
      all { luck == 1, crash },
    }
  }

  // ---------- 不変条件 ----------

  invariant committedSurvivesCrashAtAnyMoment = and {
    contentOf(s.disk.packs, recoverRows(s.disk), NAMESPACES.mapBy(ns => recoverCells(s.disk, ns))) == s.committed,
    recoverVersion(s.disk) == s.mem.ver,
  }
  invariant hostShowsCommitted =
    contentOf(s.disk.packs, s.mem.rows, NAMESPACES.mapBy(ns => cellsOf(s, ns))) == s.committed
  invariant historyNeverDangles = NAMESPACES.forall(ns =>
    historyCells(s.undo.concat(s.redo), ns).forall(cell => read(s.disk.packs, ns, cell) == expectedValue(cell)))
  invariant rowIdsAreUnique = idsOf(s.mem.rows).size() == s.mem.rows.length()
  invariant undoSkipsOnlyForeignChanges = not(s.wronglySkipped)
  invariant moveKeepsOtherRows = not(s.wronglyMoved)

  observation crashedMidWriteBack = last == "crash" and s.disk.script.ver > 0 and s.disk.journal.length() > 1
  observation undoneAfterCompaction = last == "undo" and NAMESPACES.exists(ns => s.disk.ns.get(ns).gen > 0)
  observation undoneMove = last == "undo" and s.redo.length() > 0 and match top(s.redo).change {
    | Moved(_) => true
    | Inserted(_) => false
    | Deleted(_) => false
    | TextChanged(_) => false
    | TimeChanged(_) => false
    | ExtChanged(_) => false
  }
  observation redone = last == "redo"
  observation unloadedHasUnwritten = NAMESPACES.exists(ns => not(isLoaded(ns)) and isUnwritten(s.disk, ns))

  // ---------- テスト ----------

  val safe = and {
    committedSurvivesCrashAtAnyMoment, hostShowsCommitted, historyNeverDangles, rowIdsAreUnique,
    undoSkipsOnlyForeignChanges, moveKeepsOtherRows,
  }
  action stay = become(s, last)
  action writeIfPending(ns: str): bool =
    if (s.writeBack.ns.get(ns).pending) writePack(ns).then(writeNs(ns)) else stay
  run writeAll = startWriteBack.then(writeIfPending("a")).expect(safe).then(writeIfPending("b")).expect(safe)
    .then(if (s.writeBack.scriptPending) writeScript else stay).expect(safe).then(finishWriteBack).expect(safe)
  run compactAll = startCompaction("a").then(compactPack).expect(safe).then(finishCompaction).expect(safe)
  run initWithGarbage = init.then(setExt("a", 1, false)).then(writeAll)

  run writeBackCoversUnloadedNamespaceTest =
    init.then(duplicate(1)).then(writeAll).then(crash).then(load("b"))
      .expect(safe and s.disk.journal.length() == 0 and s.mem.ext.get("b").keys() == Set(1, 2))
  run duplicateOfUnwrittenDuplicateKeepsUnloadedExtTest =
    init.then(duplicate(1)).then(duplicate(2)).then(load("b"))
      .expect(safe and s.mem.ext.get("b").keys() == Set(1, 2, 3))
  run undoDeleteRestoresExtOfLaterLoadedNamespaceTest =
    init.then(delete(1, true)).then(load("b")).then(undo).expect(safe and s.mem.ext.get("b").keys() == Set(1))
  run editDuringWriteBackSurvivesCrashTest =
    init.then(setText(1, true)).then(startWriteBack).then(setText(1, true)).then(writeScript).then(crash)
      .expect(safe and textOf(s.mem.rows, 1) == 4)
  run crashBetweenPackAndFileSwapTest = initWithGarbage.then(startCompaction("a")).then(compactPack).then(crash).expect(safe)
  run compactionWaitsForWriteBackTest =
    init.then(setExt("a", 1, false)).then(startWriteBack).then(writePack("a")).then(startCompaction("a").fail())
  run unwrittenDuplicateSurvivesCompactionTest =
    initWithGarbage.then(duplicate(1)).then(compactAll).then(crash).expect(safe)
  run compactionKeepsUndoneValueTest =
    init.then(setExt("a", 1, true)).then(writeAll).then(setExt("a", 1, false)).then(writeAll)
      .then(delete(1, true)).then(compactAll).then(undo).expect(safe and hasRow(1))
  run redoAfterCompactionTest =
    initWithGarbage.then(duplicate(1)).then(undo).then(setExt("a", 1, false)).then(writeAll).then(compactAll).then(redo)
      .expect(safe and hasRow(2))
  run redoOfDuplicateUndoneDuringCompactionTest =
    initWithGarbage.then(startCompaction("a")).then(duplicate(1)).then(compactPack).then(undo).then(finishCompaction).then(redo)
      .expect(safe and hasRow(2))
  run consecutiveUndoTest =
    init.then(setText(1, true)).then(setText(1, true)).then(undo).then(undo).expect(safe and textOf(s.mem.rows, 1) == 1)
  run undoKeepsForeignChangeTest =
    init.then(setText(1, true)).then(setText(1, false)).then(undo).expect(safe and textOf(s.mem.rows, 1) == 4)
  run undoOfTextKeepsForeignTimeTest =
    init.then(setText(1, true)).then(setTime(1, false)).then(undo)
      .expect(safe and textOf(s.mem.rows, 1) == 1 and timeOf(s.mem.rows, 1) == 4)
  run undoDeleteRestoresTimeTest =
    init.then(setTime(1, true)).then(delete(1, true)).then(undo).expect(safe and timeOf(s.mem.rows, 1) == 3)
  def order: List[int] = s.mem.rows.foldl(List(), (ids, r) => ids.append(r.id))
  run initWithThreeRows = init.then(insert(1)).then(insert(2)).expect(order == List(1, 2, 3))
  run undoAndRedoMoveTest =
    initWithThreeRows.then(move(3, 0, true)).expect(safe and order == List(3, 1, 2))
      .then(move(3, 1, true)).expect(safe and order == List(1, 3, 2))
      .then(undo).then(undo).expect(safe and order == List(1, 2, 3))
      .then(redo).then(redo).expect(safe and order == List(1, 3, 2))
  run moveSurvivesCrashDuringWriteBackTest =
    initWithThreeRows.then(startWriteBack).then(move(1, 3, true)).then(writeScript).then(crash)
      .expect(safe and order == List(2, 3, 1))
  run undoOfTextKeepsForeignMoveTest =
    initWithThreeRows.then(setText(1, true)).then(move(1, 3, false)).then(undo)
      .expect(safe and order == List(2, 3, 1) and textOf(s.mem.rows, 1) == 1)
  run undoOfMoveKeepsForeignMoveTest =
    initWithThreeRows.then(move(1, 3, true)).then(move(1, 2, false)).then(undo)
      .expect(safe and order == List(2, 1, 3))
  run undoOfMoveStaysInPlaceWithoutItsNeighbourTest =
    initWithThreeRows.then(move(2, 3, true)).then(delete(1, false)).then(undo).expect(safe and order == List(3, 2))
  run historyGoesOnWithoutFormerNeighbourTest =
    init.then(insert(1)).then(move(2, 0, true)).then(delete(1, false)).then(undo).expect(safe and order == List(2))
      .then(undo).expect(safe and order == List())
      .then(redo).then(redo).expect(safe and order == List(2))
  run settingsOfScriptSurviveCompactionTest =
    init.then(setExt("a", SCRIPT, true)).then(setExt("a", SCRIPT, true)).then(writeAll)
      .then(delete(1, true)).then(crash).then(compactAll).then(crash)
      .expect(safe and s.mem.ext.get("a").keys() == Set(SCRIPT))
  run rowIdIsNotReusedAfterCrashTest =
    init.then(delete(1, true)).then(crash).then(insert(0)).expect(safe and not(hasRow(1)))
}
