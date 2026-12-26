module sync {
  pure val CLIENTS = Set("pc", "mobile")
  pure val MAX_DROPS = 2

  // 1 行だけの Script を扱う。"expression" は自動処理が "text" から計算して書く Ext、"row" は行の存在（1 か 0）
  pure val FIELDS = Set("text", "expression", "row")
  pure val EDITABLE = Set("text", "expression")
  pure val SENT_FIRST = Set("text", "row")
  pure val SENT_LATER = Set("expression")

  // ---------- 型 ----------

  type Versioned = { value: int, ver: int }
  type Field = { value: int, ver: int, humanVer: int, auto: bool }

  // SetField は値の編集、DeleteRow は行の削除、RunEffect は元に戻せない操作、Fetch は取り直し
  type Kind = SetField | DeleteRow | RunEffect | Fetch
  type Request = {
    kind: Kind, seq: int, field: str, value: int,
    // ここまでの要求は、すべて応答を受け取った
    settled: int,
    baseVer: int,
    // 検査専用。利用者が操作したときに見えていた版
    shownVer: int,
  }
  type Result = { ok: bool, ver: int }
  type Message =
    | Diff({ prevVer: int, ver: int, field: str, value: int })
    | Committed({ prevVer: int, ver: int, field: str, value: int, seq: int })
    | Reply({ seq: int, result: Result })
    | Heartbeat({ prevVer: int, ver: int })
    | Snapshot({ ver: int, values: str -> Versioned })
    | LaterSnapshot({ ver: int, values: str -> Versioned })

  type Slot = Empty | Editing({ value: int, baseVer: int, sent: bool }) | Rejected(int)

  type Host = {
    ver: int,
    fields: str -> Field,
    results: (str, int) -> Result,
    settled: str -> int,
    sentVer: str -> int,
    restartVer: int,
  }
  type Client = {
    view: Set[str],
    connected: bool,
    fetching: bool,
    ver: int,
    snapshotVer: int,
    confirmed: str -> Versioned,
    fresh: Set[str],
    slot: str -> Slot,
    pending: List[Request],
    seq: int,
    // 検査専用
    unsettled: str -> Set[int],
    lossy: bool,
    heardVer: int,
  }
  type State = {
    host: Host,
    client: str -> Client,
    up: str -> List[Request],
    lateUp: str -> List[Request],
    down: str -> List[Message],
    downLater: str -> List[Message],
    jobs: Set[{ inputVer: int, output: int }],
    nextValue: int,
    // 検査専用
    drops: int,
    history: List[str -> int],
    commits: Set[{ field: str, ver: int, by: str }],
    timesApplied: (str, int) -> int,
    violations: Set[str],
  }

  var s: State
  var last: str

  // ---------- 補助 ----------

  pure def setClient(x: State, c: str, client: Client): State = { ...x, client: x.client.put(c, client) }
  pure def report(x: State, when: bool, name: str): State =
    if (when) { ...x, violations: x.violations.union(Set(name)) } else x
  pure def sendUp(x: State, c: str, r: Request): State = { ...x, up: x.up.put(c, x.up.get(c).append(r)) }
  pure def sendDown(x: State, c: str, m: Message): State = { ...x, down: x.down.put(c, x.down.get(c).append(m)) }
  pure def markSent(x: State, c: str): State =
    { ...x, host: { ...x.host, sentVer: x.host.sentVer.put(c, x.host.ver) } }
  pure def valuesOf(h: Host, names: Set[str]): str -> Versioned =
    names.mapBy(f => { value: h.fields.get(f).value, ver: h.fields.get(f).ver })
  pure val FETCH: Request = { kind: Fetch, seq: 0, field: "", value: 0, settled: 0, baseVer: 0, shownVer: 0 }

  // ---------- Host ----------

  pure def rowExists(h: Host): bool = h.fields.get("row").value == 1

  // 人の Op は人の変更とだけ衝突する。元に戻せない操作は対象の欄の版だけを見る
  pure def accepts(h: Host, r: Request): bool = rowExists(h) and match r.kind {
    | SetField => h.fields.get(r.field).humanVer <= r.baseVer
    | DeleteRow => FIELDS.forall(f => h.fields.get(f).humanVer <= r.baseVer)
    | RunEffect => h.fields.get(r.field).ver <= r.baseVer
    | Fetch => true
  }

  // author は応答を受け取る Client。いなければ "" で、全員に差分として配る
  pure def commit(x: State, fieldName: str, value: int, by: str, author: str, seq: int): State = {
    pure val ver = x.host.ver + 1
    pure val auto = by == "auto"
    pure val humanVer = if (auto) x.host.fields.get(fieldName).humanVer else ver
    pure val committed = { ...x,
      host: { ...x.host, ver: ver,
        fields: x.host.fields.put(fieldName, { value: value, ver: ver, humanVer: humanVer, auto: auto }) },
      history: x.history.append(x.history[x.history.length() - 1].put(fieldName, value)),
      commits: x.commits.union(Set({ field: fieldName, ver: ver, by: by })) }
    CLIENTS.filter(c => x.client.get(c).connected).fold(committed, (acc, c) => {
      pure val change = { prevVer: x.host.sentVer.get(c), ver: ver, field: fieldName, value: value }
      if (c == author)
        markSent(sendDown(acc, c, Committed({ prevVer: change.prevVer, ver: ver, field: fieldName, value: value, seq: seq })), c)
      else if (x.client.get(c).view.contains(fieldName)) markSent(sendDown(acc, c, Diff(change)), c)
      else acc
    })
  }

  pure def reply(x: State, c: str, seq: int, result: Result, live: bool): State =
    if (live) sendDown(x, c, Reply({ seq: seq, result: result })) else x

  pure def sendSnapshot(x: State, c: str): State = {
    pure val view = x.client.get(c).view
    pure val later = view.intersect(SENT_LATER)
    pure val y = markSent(sendDown(x, c,
      Snapshot({ ver: x.host.ver, values: valuesOf(x.host, view.intersect(SENT_FIRST)) })), c)
    if (later == Set()) y
    else { ...y, downLater: y.downLater.put(c,
      y.downLater.get(c).append(LaterSnapshot({ ver: x.host.ver, values: valuesOf(x.host, later) }))) }
  }

  pure def changedByOthers(x: State, c: str, fieldName: str, since: int): bool =
    x.commits.exists(k => k.field == fieldName and k.ver > since and not(Set(c, "auto").contains(k.by)))
  pure def auditAccepted(x: State, c: str, r: Request): State = match r.kind {
    | SetField => report(x, changedByOthers(x, c, r.field, r.shownVer), "overwroteUnseenEdit")
    | DeleteRow => report(x, FIELDS.exists(f => changedByOthers(x, c, f, r.shownVer)), "deletedUnseenEdit")
    | RunEffect => x
    | Fetch => x
  }
  // Host の再起動をまたいだ Op の安全側の拒否は許す
  pure def auditRejected(x: State, c: str, r: Request): State = {
    pure val unavoidable = or { not(rowExists(x.host)), r.shownVer < x.host.restartVer }
    match r.kind {
      | SetField => report(x, not(unavoidable) and not(changedByOthers(x, c, r.field, r.shownVer)), "rejectedWithoutConflict")
      | RunEffect => report(x, not(unavoidable) and x.host.fields.get(r.field).ver <= r.shownVer, "rejectedWithoutConflict")
      | DeleteRow => x
      | Fetch => x
    }
  }

  // 応答を受け取り終えた要求の結果は、再送されないので捨てる
  pure def remember(x: State, c: str, r: Request, result: Result): State = {
    pure val settled = if (r.settled > x.host.settled.get(c)) r.settled else x.host.settled.get(c)
    pure val results = x.host.results.put((c, r.seq), result)
    pure val kept = results.keys().filter(k => k._1 != c or k._2 > settled)
    { ...x, host: { ...x.host,
      settled: x.host.settled.put(c, settled), results: kept.mapBy(k => results.get(k)) } }
  }

  // live は今の接続から届いた要求か。切れた接続から遅れて届いた要求には応答できない
  pure def handle(x: State, c: str, r: Request, live: bool): State = {
    pure val id = (c, r.seq)
    if (r.kind == Fetch) { if (live) sendSnapshot(x, c) else x }
    else if (r.seq <= x.host.settled.get(c)) x
    else if (x.host.results.keys().contains(id)) reply(x, c, r.seq, x.host.results.get(id), live)
    else {
      pure val ok = accepts(x.host, r)
      pure val result = { ok: ok, ver: if (ok and r.kind != RunEffect) x.host.ver + 1 else 0 }
      pure val y = remember(x, c, r, result)
      if (not(ok)) reply(auditRejected(y, c, r), c, r.seq, result, live)
      else {
        pure val count = if (x.timesApplied.keys().contains(id)) x.timesApplied.get(id) else 0
        pure val z = auditAccepted({ ...y, timesApplied: x.timesApplied.put(id, count + 1) }, c, r)
        if (r.kind == RunEffect) reply(z, c, r.seq, result, live)
        else commit(z, r.field, r.value, c, if (live) c else "", r.seq)
      }
    }
  }

  // ---------- Client の受信 ----------

  pure def startFetch(x: State, c: str): State = {
    pure val y = sendUp(setClient(x, c, { ...x.client.get(c), fetching: true }), c, FETCH)
    x.client.get(c).pending.foldl(y, (acc, r) => sendUp(acc, c, r))
  }
  pure def confirm(client: Client, fieldName: str, v: Versioned): Client =
    if (v.ver > client.confirmed.get(fieldName).ver) { ...client, confirmed: client.confirmed.put(fieldName, v) } else client

  pure def refresh(client: Client, fieldName: str): Client = { ...client, fresh: client.fresh.union(Set(fieldName)) }

  // 送信後に入力された値は、応答が届いても slot に残す
  pure def settleSlot(slot: Slot, sent: int, result: Result): Slot = match slot {
    | Empty => if (result.ok) Empty else Rejected(sent)
    | Editing(e) =>
        if (not(result.ok)) Rejected(e.value)
        else if (e.value == sent) Empty
        else Editing({ ...e, baseVer: result.ver })
    | Rejected(v) => Rejected(v)
  }
  pure def settle(client: Client, seq: int, result: Result): Client =
    client.pending.select(r => r.seq == seq).foldl(client, (acc, r) => {
      pure val rest = { ...acc, pending: acc.pending.select(p => p.seq != seq) }
      pure val settled =
        if (r.kind == SetField) { ...rest,
          slot: rest.slot.put(r.field, settleSlot(rest.slot.get(r.field), r.value, result)),
          unsettled: if (result.ok) rest.unsettled.put(r.field, rest.unsettled.get(r.field).exclude(Set(r.value))) else rest.unsettled }
        else rest
      if (result.ok and r.kind != RunEffect) confirm(settled, r.field, { value: r.value, ver: result.ver }) else settled
    })

  pure def advance(x: State, c: str, client: Client, prevVer: int, ver: int): State =
    if (client.fetching) setClient(x, c, client)
    else if (client.ver == prevVer) setClient(x, c, { ...client, ver: ver })
    else startFetch(report(setClient(x, c, client), not(client.lossy), "fetchedWithoutLoss"), c)

  pure def receive(x: State, c: str, m: Message): State = {
    pure val client = x.client.get(c)
    match m {
      | Diff(d) => {
          pure val updated =
            if (client.ver == d.prevVer) refresh(confirm(client, d.field, { value: d.value, ver: d.ver }), d.field) else client
          advance(x, c, if (client.fetching) client else updated, d.prevVer, d.ver)
        }
      | Committed(k) =>
          advance(x, c, refresh(settle(client, k.seq, { ok: true, ver: k.ver }), k.field), k.prevVer, k.ver)
      | Reply(r) => {
          pure val y = setClient(x, c, settle(client, r.seq, r.result))
          if (not(client.fetching) and r.result.ver > client.ver)
            startFetch(report(y, not(client.lossy), "fetchedWithoutLoss"), c)
          else y
        }
      | Heartbeat(h) =>
          if (client.fetching) startFetch(x, c)
          else {
            pure val y = advance(x, c, client, h.prevVer, h.ver)
            if (y.client.get(c).fetching) y
            else {
              pure val heard = { ...y.client.get(c), heardVer: if (client.pending == List()) h.ver else client.heardVer }
              client.pending.foldl(setClient(y, c, heard), (acc, r) => sendUp(acc, c, r))
            }
          }
      | Snapshot(n) => setClient(x, c, { ...client,
          ver: n.ver, snapshotVer: n.ver, fetching: false, lossy: false,
          confirmed: n.values.keys().fold(client.confirmed, (acc, f) => acc.put(f, n.values.get(f))),
          fresh: n.values.keys() })
      | LaterSnapshot(n) => {
          // 後から届く分は、同じ取り直しのもので、差分がまだ届いていない欄にだけ使う
          pure val usable =
            if (n.ver == client.snapshotVer and not(client.fetching)) n.values.keys().exclude(client.fresh) else Set()
          setClient(x, c, { ...client,
            confirmed: usable.fold(client.confirmed, (acc, f) => acc.put(f, n.values.get(f))),
            fresh: client.fresh.union(usable) })
        }
    }
  }

  // ---------- Client の操作 ----------

  pure def typeValue(x: State, c: str, fieldName: str): State = {
    pure val client = x.client.get(c)
    pure val baseVer = match client.slot.get(fieldName) {
      | Editing(e) => e.baseVer
      | Empty => client.confirmed.get(fieldName).ver
      | Rejected(_) => client.confirmed.get(fieldName).ver
    }
    { ...setClient(x, c, { ...client,
        slot: client.slot.put(fieldName, Editing({ value: x.nextValue, baseVer: baseVer, sent: false })),
        unsettled: client.unsettled.put(fieldName, Set(x.nextValue)) }),
      nextValue: x.nextValue + 1 }
  }
  pure def request(x: State, c: str, r: Request): State = {
    pure val client = x.client.get(c)
    pure val settled = if (client.pending == List()) client.seq else client.pending.head().seq - 1
    pure val numbered = { ...r, seq: client.seq + 1, settled: settled }
    sendUp(setClient(x, c, { ...client,
      seq: numbered.seq, pending: client.pending.append(numbered), heardVer: -1 }), c, numbered)
  }
  pure def sendSlot(x: State, c: str, fieldName: str): State = match x.client.get(c).slot.get(fieldName) {
    | Editing(e) => {
        pure val slot = x.client.get(c).slot.put(fieldName, Editing({ ...e, sent: true }))
        request(setClient(x, c, { ...x.client.get(c), slot: slot }), c,
          { kind: SetField, seq: 0, field: fieldName, value: e.value, settled: 0, baseVer: e.baseVer, shownVer: e.baseVer })
      }
    | Empty => x
    | Rejected(_) => x
  }

  // ---------- 接続と再起動 ----------

  pure def cut(x: State, c: str, arrivesLate: bool): State =
    { ...setClient(x, c, { ...x.client.get(c), connected: false, lossy: true, heardVer: -1 }),
      up: x.up.put(c, List()),
      lateUp: if (arrivesLate) x.lateUp.put(c, x.lateUp.get(c).concat(x.up.get(c))) else x.lateUp,
      down: x.down.put(c, List()),
      downLater: x.downLater.put(c, List()) }

  // 欄ごとの版はメモリにしかない。再起動後は、それ以前の版を基準にした Op を人の値に対して受け付けない
  pure def restartHost(x: State): State = {
    pure val y = CLIENTS.fold(x, (acc, c) => cut(acc, c, false))
    { ...y,
      host: { ...x.host, restartVer: x.host.ver, fields: FIELDS.mapBy(f => {
        pure val old = x.host.fields.get(f)
        { ...old, ver: x.host.ver, humanVer: if (old.auto) 0 else x.host.ver } }) },
      lateUp: CLIENTS.mapBy(_ => List()),
      jobs: Set() }
  }

  // ---------- 遷移 ----------

  action become(x: State, name: str): bool = all { s' = x, last' = name }

  action initWith(mobileView: Set[str]): bool = {
    val initial = Map("text" -> 0, "expression" -> 0, "row" -> 1)
    become({
      host: {
        ver: 0, restartVer: 0, results: Map(), settled: CLIENTS.mapBy(_ => 0), sentVer: CLIENTS.mapBy(_ => 0),
        fields: FIELDS.mapBy(f => { value: initial.get(f), ver: 0, humanVer: 0, auto: f == "expression" }) },
      client: CLIENTS.mapBy(c => {
        val view = if (c == "pc") FIELDS else mobileView
        { view: view, connected: true, fetching: false, ver: 0, snapshotVer: 0,
          confirmed: FIELDS.mapBy(f => { value: initial.get(f), ver: 0 }), fresh: view,
          slot: EDITABLE.mapBy(_ => Empty), pending: List(), seq: 0,
          unsettled: EDITABLE.mapBy(_ => Set()), lossy: false, heardVer: 0 } }),
      up: CLIENTS.mapBy(_ => List()), lateUp: CLIENTS.mapBy(_ => List()),
      down: CLIENTS.mapBy(_ => List()), downLater: CLIENTS.mapBy(_ => List()),
      jobs: Set(), nextValue: 1,
      drops: 0, history: List(initial), commits: Set(), timesApplied: Map(), violations: Set(),
    }, "init")
  }
  action init = {
    nondet mobileView = Set(FIELDS, SENT_FIRST).oneOf()
    initWith(mobileView)
  }

  def client(c: str): Client = s.client.get(c)
  def seesRow(c: str): bool = client(c).confirmed.get("row").value == 1
  def isIdle(c: str): bool = and {
    client(c).connected, not(client(c).fetching), seesRow(c), EDITABLE.forall(f => client(c).slot.get(f) == Empty) }
  def hasUnsent(c: str, fieldName: str): bool = match client(c).slot.get(fieldName) {
    | Editing(e) => not(e.sent)
    | Empty => false
    | Rejected(_) => false
  }
  def isRejected(c: str, fieldName: str): bool = match client(c).slot.get(fieldName) {
    | Rejected(_) => true
    | Empty => false
    | Editing(_) => false
  }

  action typeInto(c: str, fieldName: str): bool = all {
    client(c).connected, seesRow(c), client(c).fresh.contains(fieldName), become(typeValue(s, c, fieldName), "typeInto") }
  // 送信中の Op は欄ごとに 1 つ
  def canSend(c: str, fieldName: str): bool = and {
    client(c).connected, hasUnsent(c, fieldName),
    client(c).pending.select(r => r.kind == SetField and r.field == fieldName) == List() }
  action send(c: str, fieldName: str): bool = all {
    canSend(c, fieldName),
    become(sendSlot(s, c, fieldName), "send") }
  action discard(c: str, fieldName: str): bool = all {
    isRejected(c, fieldName),
    become(setClient(s, c, { ...client(c),
      slot: client(c).slot.put(fieldName, Empty), unsettled: client(c).unsettled.put(fieldName, Set()) }), "discard") }
  action runEffect(c: str): bool = all {
    isIdle(c), become(request(s, c, { kind: RunEffect, seq: 0, field: "text", value: 0, settled: 0,
      baseVer: client(c).ver, shownVer: client(c).ver }), "runEffect") }
  action deleteRow(c: str): bool = all {
    isIdle(c), become(request(s, c, { kind: DeleteRow, seq: 0, field: "row", value: 0, settled: 0,
      baseVer: client(c).ver, shownVer: client(c).ver }), "deleteRow") }

  action hostReceive(c: str): bool = all {
    s.up.get(c) != List(),
    become(handle({ ...s, up: s.up.put(c, s.up.get(c).tail()) }, c, s.up.get(c).head(), true), "hostReceive") }
  action hostReceiveLate(c: str): bool = all {
    s.lateUp.get(c) != List(),
    become(handle({ ...s, lateUp: s.lateUp.put(c, s.lateUp.get(c).tail()) }, c, s.lateUp.get(c).head(), false), "hostReceiveLate") }
  action clientReceive(c: str): bool = all {
    s.down.get(c) != List(),
    become(receive({ ...s, down: s.down.put(c, s.down.get(c).tail()) }, c, s.down.get(c).head()), "clientReceive") }
  // 差分は後送りの分を追い越せるが、後送りの分は同じ取り直しの Snapshot を追い越さない
  action clientReceiveLater(c: str): bool = all {
    s.downLater.get(c) != List(),
    s.down.get(c).select(m => match m {
      | Snapshot(_) => true
      | Diff(_) => false
      | Committed(_) => false
      | Reply(_) => false
      | Heartbeat(_) => false
      | LaterSnapshot(_) => false
    }) == List(),
    become(receive({ ...s, downLater: s.downLater.put(c, s.downLater.get(c).tail()) }, c, s.downLater.get(c).head()), "clientReceiveLater") }
  action heartbeat(c: str): bool = all {
    client(c).connected, s.up.get(c) == List(), s.down.get(c) == List(), client(c).heardVer != s.host.ver,
    become(markSent(sendDown(s, c, Heartbeat({ prevVer: s.host.sentVer.get(c), ver: s.host.ver })), c), "heartbeat") }

  action startJob = all {
    s.jobs.size() < 2, rowExists(s.host),
    become({ ...s, nextValue: s.nextValue + 1,
      jobs: s.jobs.union(Set({ inputVer: s.host.fields.get("text").ver, output: s.nextValue })) }, "startJob") }
  action finishJob = all {
    s.jobs != Set(),
    {
      nondet job = s.jobs.oneOf()
      val rest = { ...s, jobs: s.jobs.exclude(Set(job)) }
      val inputUnchanged = s.host.fields.get("text").ver == job.inputVer
      if (rowExists(s.host) and inputUnchanged and s.host.fields.get("expression").auto)
        become(report(commit(rest, "expression", job.output, "auto", "", 0), not(inputUnchanged), "wroteStaleResult"), "autoWrite")
      else become(rest, "discardJob")
    } }

  action dropUp(c: str): bool = all {
    s.drops < MAX_DROPS, s.up.get(c) != List(),
    become({ ...setClient(s, c, { ...client(c), lossy: true, heardVer: -1 }),
      drops: s.drops + 1, up: s.up.put(c, s.up.get(c).tail()) }, "dropUp") }
  action dropDown(c: str): bool = all {
    s.drops < MAX_DROPS, s.down.get(c) != List(),
    become({ ...setClient(s, c, { ...client(c), lossy: true, heardVer: -1 }),
      drops: s.drops + 1, down: s.down.put(c, s.down.get(c).tail()) }, "dropDown") }
  action disconnect(c: str, arrivesLate: bool): bool = all {
    client(c).connected, become(cut(s, c, arrivesLate), "disconnect") }
  action reconnect(c: str): bool = all {
    not(client(c).connected),
    become(startFetch(setClient(s, c, { ...client(c), connected: true }), c), "reconnect") }
  action restart = all { s.host.ver > s.host.restartVer, become(restartHost(s), "restart") }

  action step = {
    nondet c = CLIENTS.oneOf()
    nondet fieldName = EDITABLE.oneOf()
    nondet arrivesLate = Set(true, false).oneOf()
    nondet luck = 1.to(10).oneOf()
    any {
      all { luck <= 6, typeInto(c, fieldName) }, send(c, fieldName), discard(c, fieldName), all { luck <= 3, runEffect(c) },
      all { luck == 1, deleteRow(c) },
      hostReceive(c), hostReceive(c), clientReceive(c), clientReceive(c), clientReceiveLater(c), hostReceiveLate(c), heartbeat(c),
      startJob, finishJob,
      all { luck <= 2, dropUp(c) }, all { luck <= 2, dropDown(c) },
      all { luck == 1, disconnect(c, arrivesLate) }, reconnect(c), all { luck == 1, restart },
    }
  }

  // ---------- 不変条件 ----------

  def isQuiet(c: str): bool = and {
    client(c).connected, client(c).heardVer == s.host.ver,
    s.up.get(c) == List(), s.lateUp.get(c) == List(), s.down.get(c) == List(), s.downLater.get(c) == List() }

  invariant quietClientMatchesHost = CLIENTS.filter(c => isQuiet(c)).forall(c => and {
    not(client(c).fetching), client(c).pending == List(), client(c).view.subseteq(client(c).fresh),
    client(c).view.forall(f => client(c).confirmed.get(f).value == s.host.fields.get(f).value) })
  invariant confirmedMatchesOneVersion =
    CLIENTS.filter(c => client(c).connected and not(client(c).fetching)).forall(c =>
      client(c).fresh.forall(f => client(c).confirmed.get(f).value == s.history[client(c).ver].get(f)))
  invariant unsettledInputStaysVisible = CLIENTS.forall(c => EDITABLE.forall(f =>
    client(c).unsettled.get(f).forall(v => match client(c).slot.get(f) {
      | Editing(e) => e.value == v
      | Rejected(r) => r == v
      | Empty => false
    })))
  invariant requestAppliesAtMostOnce = s.timesApplied.keys().forall(id => s.timesApplied.get(id) == 1)
  invariant autoNeverOverwritesHuman = s.commits.filter(k => k.by == "auto").forall(auto =>
    not(s.commits.exists(k => k.field == auto.field and k.by != "auto" and k.ver < auto.ver)))
  invariant autoWritesOnlyFreshResults = not(s.violations.contains("wroteStaleResult"))
  invariant nothingUnseenIsLost = s.violations.intersect(Set("overwroteUnseenEdit", "deletedUnseenEdit")) == Set()
  invariant rejectsOnlyRealConflicts = not(s.violations.contains("rejectedWithoutConflict"))
  invariant fetchesOnlyAfterLoss = not(s.violations.contains("fetchedWithoutLoss"))

  observation recoveredFromDrop = s.drops > 0 and CLIENTS.forall(c => isQuiet(c)) and s.host.ver > 1
  observation quietAfterFetch = CLIENTS.exists(c => isQuiet(c) and client(c).snapshotVer > 0)
  observation rejected = CLIENTS.exists(c => isRejected(c, "text"))
  observation lateRequestArrived = last == "hostReceiveLate"
  observation humanOverwroteAuto = not(s.host.fields.get("expression").auto) and s.commits.exists(k => k.by == "auto")
  observation committedAfterRestart = s.host.restartVer > 0 and s.host.ver > s.host.restartVer

  // ---------- テスト ----------

  val safe = and {
    quietClientMatchesHost, confirmedMatchesOneVersion, unsettledInputStaysVisible, requestAppliesAtMostOnce,
    autoNeverOverwritesHuman, autoWritesOnlyFreshResults, nothingUnseenIsLost, rejectsOnlyRealConflicts, fetchesOnlyAfterLoss,
  }
  def hostValue(fieldName: str): int = s.host.fields.get(fieldName).value
  def confirmedValue(c: str, fieldName: str): int = client(c).confirmed.get(fieldName).value

  run start = initWith(SENT_FIRST)
  run edit(c: str, fieldName: str): bool = typeInto(c, fieldName).then(send(c, fieldName)).then(hostReceive(c))
  run autoWrite = startJob.then(finishJob)
  run refetch(c: str): bool = reconnect(c).then(hostReceive(c)).then(clientReceive(c))

  run editHidingNewerChangeIsRejectedVisiblyTest =
    start.then(typeInto("pc", "text")).then(edit("mobile", "text")).then(clientReceive("pc"))
      .then(send("pc", "text")).then(hostReceive("pc")).then(clientReceive("pc"))
      .expect(safe and client("pc").slot.get("text") == Rejected(1) and confirmedValue("pc", "text") == 2)
  run continuedTypingSurvivesCommitTest =
    start.then(typeInto("pc", "text")).then(send("pc", "text")).then(typeInto("pc", "text")).expect(not(canSend("pc", "text")))
      .then(hostReceive("pc")).then(clientReceive("pc")).expect(safe and hasUnsent("pc", "text"))
      .then(send("pc", "text")).then(hostReceive("pc")).then(clientReceive("pc"))
      .expect(safe and client("pc").slot.get("text") == Empty and hostValue("text") == 2)
  run continuedTypingSurvivesRejectionTest =
    start.then(edit("mobile", "text")).then(typeInto("pc", "text")).then(send("pc", "text")).then(typeInto("pc", "text"))
      .then(hostReceive("pc")).then(clientReceive("pc")).then(clientReceive("pc"))
      .expect(safe and client("pc").slot.get("text") == Rejected(3))
  run commitAfterLostDiffStaysConfirmedTest =
    start.then(autoWrite).then(edit("pc", "text")).then(dropDown("pc")).then(clientReceive("pc"))
      .expect(safe and confirmedValue("pc", "text") == hostValue("text"))
      .then(typeInto("pc", "text")).then(send("pc", "text")).then(hostReceive("pc")).then(hostReceive("pc"))
      .expect(safe and hostValue("text") == 3)
  run humanWinsOverAutoTest =
    start.then(typeInto("pc", "expression")).then(autoWrite).then(send("pc", "expression")).then(hostReceive("pc"))
      .expect(safe and hostValue("expression") == 1)
  run autoDoesNotOverwriteHumanTest =
    start.then(startJob).then(edit("pc", "expression")).then(finishJob).expect(safe and hostValue("expression") == 2)
  run autoDiscardsResultOfChangedInputTest =
    start.then(startJob).then(edit("pc", "text")).then(finishJob).expect(safe and hostValue("expression") == 0)
  run effectRunsOnceAcrossRestartTest =
    start.then(edit("mobile", "text")).then(clientReceive("pc")).then(runEffect("pc")).then(hostReceive("pc"))
      .then(restart).then(refetch("pc")).then(hostReceive("pc")).then(clientReceive("pc"))
      .expect(safe and client("pc").pending == List())
  run editBasedOnVersionBeforeRestartIsRejectedTest =
    start.then(typeInto("pc", "text")).then(edit("mobile", "text")).then(restart).then(refetch("pc"))
      .then(send("pc", "text")).then(hostReceive("pc")).expect(safe and hostValue("text") == 2)
  run lostLastDiffIsRecoveredTest =
    start.then(edit("mobile", "text")).then(dropDown("pc")).then(heartbeat("pc")).then(clientReceive("pc"))
      .then(hostReceive("pc")).then(clientReceive("pc")).then(clientReceiveLater("pc")).then(heartbeat("pc")).then(clientReceive("pc"))
      .expect(safe and isQuiet("pc") and confirmedValue("pc", "text") == 1)
  run resentRequestGetsFirstResultTest =
    start.then(edit("pc", "text")).then(disconnect("pc", false)).then(refetch("pc")).then(hostReceive("pc")).then(clientReceive("pc"))
      .expect(safe and client("pc").pending == List() and client("pc").slot.get("text") == Empty)
  run unseenFieldDoesNotTriggerFetchTest =
    start.then(autoWrite).then(edit("pc", "text")).then(clientReceive("mobile"))
      .expect(safe and not(client("mobile").fetching) and confirmedValue("mobile", "text") == 2)
  run laterSnapshotDoesNotOverwriteDiffTest =
    start.then(disconnect("pc", false)).then(refetch("pc")).then(autoWrite).then(clientReceive("pc")).then(clientReceiveLater("pc"))
      .expect(safe and confirmedValue("pc", "expression") == 1)
  run effectIgnoresUnrelatedChangeTest =
    start.then(autoWrite).then(runEffect("pc")).then(hostReceive("pc")).expect(safe and s.timesApplied.keys() == Set(("pc", 1)))
  run deleteDoesNotDestroyUnseenEditTest =
    start.then(edit("pc", "text")).then(deleteRow("mobile")).then(hostReceive("mobile")).expect(safe and rowExists(s.host))
}
