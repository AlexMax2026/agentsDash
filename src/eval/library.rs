use super::*;
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
pub(super) struct Import {
    config: Config,
    started: i64,
    records: Vec<Sample>,
    profile: Profile,
    public: Option<dubias::Ranking>,
    expected: Option<Value>,
}

/// Scores samples. It takes the detector, so the command does it and not the resident process.
pub(super) fn prepare(q: &Value) -> Result<Import> {
    let mut cfg = config(&q["config"], None)?;
    ensure!(q["deck"] == cfg.version(), "Use the current fixed deck.");
    cfg.details = false;
    cfg.interval = 0;
    cfg.rounds = 1;
    let deck = cfg.deck();
    let rows = q["samples"]
        .as_array()
        .context("Expected isolated samples.")?;
    ensure!(
        rows.len() == deck.len(),
        "Supply one ordered result per question, including failures."
    );
    let ts = q["started"]
        .as_i64()
        .filter(|v| *v > 0 && *v <= now())
        .context("Use the actual start time in Unix milliseconds.")?;
    let mut records = Vec::with_capacity(deck.len());
    for (p, v) in deck.iter().zip(rows) {
        ensure!(
            v["probe"] == p.id,
            "Probe ID or order differs from this deck."
        );
        let amount = |k: &str| v[k].as_u64().filter(|v| *v <= 1_000_000_000);
        let field = |k: &str| {
            v[k].as_str()
                .filter(|s| deck::safe(s))
                .unwrap_or("")
                .to_owned()
        };
        let mut s = Sample {
            probe: p.id.clone(),
            at: ts,
            input: amount("input"),
            output: amount("output"),
            first_ms: amount("firstMs"),
            returned: field("returned"),
            fingerprint: field("fingerprint"),
            cached: amount("cached"),
            ..Default::default()
        };
        match v["state"].as_str().unwrap_or("Valid") {
            "Valid" => s.extract(p, v["answer"].as_str().unwrap_or(""), false),
            status @ ("Refused"
            | "Empty"
            | "Truncated"
            | "Rate limited"
            | "Timeout"
            | "Unsupported or restricted"
            | "Missing usage") => s.state = status.to_owned(),
            _ => bail!("Unknown sample state."),
        }
        records.push(s);
    }
    let public = dubias::evaluate(&cfg, &records, None);
    let mut prof = score::profile(&cfg, &records);
    if cfg.is_public() {
        ensure!(
            !prof.usable || public.is_some(),
            "Could not load or score the public reference bank."
        );
        prof.usable = public.as_ref().is_some_and(|r| r.reason.is_none());
    }
    Ok(Import {
        config: cfg,
        started: ts,
        records,
        profile: prof,
        public,
        expected: q.get("expected").cloned(),
    })
}

pub(super) fn import(db: &Connection, new: Import) -> Result<Value> {
    let Import {
        config: cfg,
        started: ts,
        records,
        profile: prof,
        public,
        expected,
    } = new;
    let digest = prof
        .digest
        .as_deref()
        .context("Incomplete scoring evidence.")?;
    ensure!(
        ts >= cutoff(db)?.max(1_577_836_800_000),
        "Use a start time in 2020 or later within the retention period."
    );
    ensure!(
        !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM runs WHERE scope=? AND model=? AND (started=? OR json_extract(profile,'$.digest')=?))",
            params![cfg.group(), cfg.model, ts, digest],
            |r| r.get::<_, bool>(0)
        )?,
        "This session was already imported."
    );
    db.execute("INSERT INTO runs(job,started,finished,cfg,scope,model,parent,state) VALUES(0,?,?,?,?,?,0,'Imported')",
        params![ts,ts,encode(&cfg)?,cfg.group(),cfg.model])?;
    let id = db.last_insert_rowid();
    for (n, s) in records.iter().enumerate() {
        put(db, id, n, &cfg, s)?;
    }
    db.execute(
        "UPDATE runs SET profile=? WHERE id=?",
        params![encode(&prof)?, id],
    )?;
    report(db, id, &cfg, &prof, public)?;
    if let Some(expected) = expected {
        label(db, &json!({"id":id,"expected":expected}))?;
    }
    Ok(json!({"id":id}))
}

fn calibration_run(db: &Connection, id: i64) -> Result<(String, String, Profile)> {
    let (scope,model,raw):(String,String,String)=db.query_row(
        "SELECT scope,model,profile FROM runs WHERE id=? AND state IN ('Complete','Imported') AND pruned=0 AND id NOT IN (SELECT run FROM controls) AND finished>=?",
        params![id,cutoff(db)?],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).context("Select a completed run with retained evidence.")?;
    let p: Profile = serde_json::from_str(&raw)?;
    ensure!(
        p.scorer == SCORER && p.digest.is_some(),
        "Collect new runs with the current scorer before calibration."
    );
    ensure!(
        !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM controls JOIN runs ON runs.id=controls.run
         WHERE json_extract(profile,'$.digest')=?)",
            [&p.digest],
            |r| r.get::<_, bool>(0)
        )?,
        "Control evidence cannot be reused for calibration."
    );
    ensure!(p.usable, "Not enough valid samples for calibration.");
    Ok((scope, model, p))
}
pub(super) fn baseline(db: &Connection, q: &Value) -> Result<Value> {
    let id = get_id(q)?;
    let other = q["holdout"]
        .as_i64()
        .context("Choose a separate holdout run.")?;
    ensure!(id != other, "Do not calibrate against the training run.");
    let (group, model, mut p) = calibration_run(db, id)?;
    let (g, m, hold) = calibration_run(db, other)?;
    ensure!(
        group == g && model == m,
        "Model, entry or conditions differ."
    );
    ensure!(
        p.digest != hold.digest,
        "Use independent training and holdout samples."
    );
    let comparison = score::distance(&p, &hold).context("No comparable evidence.")?;
    let calibration = comparison.total;
    p.holdout_digest = hold.digest;
    for (family, mut noise) in comparison.families {
        // Tokenizer probes occur once per run, so only their holdout distance is available.
        for split in [&p.stability_by_family, &hold.stability_by_family] {
            if let Some(value) = split.get(&family) {
                noise = noise.max(*value);
            }
        }
        p.noise.insert(family.clone(), noise);
        if noise <= 0.25 {
            p.thresholds.insert(family, (noise * 1.5 + 0.02).min(0.32));
        }
    }
    let threshold = *p
        .thresholds
        .get("numbers")
        .context("Number samples are unstable. Collect independent controls again.")?;
    db.execute("INSERT INTO baselines(scope,model,source,holdout,created,trusted,threshold,calibration,profile) VALUES(?,?,?,?,?,?,?,?,?)",
        params![group,model,id,other,now(),q["trusted"]==true,threshold,calibration,encode(&p)?])?;
    Ok(
        json!({"id":db.last_insert_rowid(),"threshold":threshold,"distance":calibration,"thresholds":p.thresholds,"noise":p.noise}),
    )
}
fn references(db: &Connection, scope: &str, id: i64) -> Result<Vec<Baseline>> {
    let mut stmt=db.prepare("SELECT id,model,source,holdout,created,trusted,threshold,calibration,profile FROM baselines
      WHERE id IN (SELECT max(id) FROM baselines WHERE scope=? GROUP BY model)
      AND source!=?2 AND holdout!=?2 AND json_extract(profile,'$.scorer')=?3 ORDER BY id")?;
    let mut rows = stmt.query(params![scope, id, SCORER])?;
    let mut out = vec![];
    while let Some(r) = rows.next()? {
        out.push(Baseline {
            id: r.get(0)?,
            model: r.get(1)?,
            source: r.get(2)?,
            holdout: r.get(3)?,
            created: r.get(4)?,
            trusted: r.get(5)?,
            threshold: r.get(6)?,
            calibration: r.get(7)?,
            profile: serde_json::from_str(&r.get::<_, String>(8)?)?,
        })
    }
    Ok(out)
}
pub(super) fn report(
    db: &Connection,
    id: i64,
    c: &Config,
    p: &Profile,
    public: Option<dubias::Ranking>,
) -> Result<i64> {
    let scope = c.group();
    let refs = references(db, &scope, id)?;
    let own = refs.iter().find(|b| b.model == c.model);
    let (ts, state, scorer): (i64, String, Option<String>) = db.query_row(
        "SELECT started,state,json_extract(profile,'$.scorer') FROM runs WHERE id=?",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    ensure!(
        scorer.as_deref() == Some(c.scorer()),
        "This run used an older scorer. Collect new samples to score it again."
    );
    let usable = p.usable && matches!(state.as_str(), "Complete" | "Imported");
    let ranking = if usable {
        score::candidates(p, &refs)
    } else {
        vec![]
    };
    let declared = ranking.iter().find(|r| r.model == c.model);
    let mut trusted = ranking.iter().filter(|r| r.matched && r.trusted);
    let route = trusted
        .next()
        .filter(|_| trusted.next().is_none())
        .map(|r| r.model.as_str())
        .unwrap_or("");
    let version: i64 = db.query_row(
        "SELECT coalesce(max(id),0) FROM baselines WHERE scope=?",
        [&scope],
        |r| r.get(0),
    )?;
    // Choose the adjacent usable run first. Filtering by version or label here
    // would skip a recovery and manufacture a streak after a rescore.
    let mut prior = Value::Null;
    if let Some(baseline) = own {
        let raw: Option<String> = db
            .query_row(
                "SELECT report FROM reports WHERE run=(
                SELECT id FROM runs WHERE scope=? AND model=? AND started<?
                AND state IN ('Complete','Imported') AND json_extract(profile,'$.usable')=1
                ORDER BY started DESC,id DESC LIMIT 1)
             ORDER BY id DESC LIMIT 1",
                params![scope, c.model, ts],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten();
        if let Some(raw) = raw {
            let result: Value = serde_json::from_str(&raw)?;
            if result["baseline"] == baseline.id
                && result["referenceVersion"] == version
                && result["scorer"] == SCORER
            {
                prior = result;
            }
        }
    }
    let changed = declared.is_some_and(|r| !r.matched);
    let repeated = changed && prior["deviation"] == true;
    let mut findings = vec![];
    for reference in &refs {
        for (family, noise) in &reference.profile.noise {
            if *noise > 0.25 {
                findings.push(format!(
                    "{}: excluded unstable {family} evidence (noise {noise:.3}).",
                    reference.model
                ));
            }
        }
    }
    if p.returned.keys().any(|m| m != &c.model) {
        findings.push("Different returned ID. Check the alias or model version.".to_owned())
    }
    if p.returned.is_empty() {
        findings.push("The service did not report a model ID.".to_owned())
    }
    if let Some(client) = c.signed_in() {
        findings.push(format!(
            "Measured through {} {}. Its built-in instructions can shift the result, so compare runs from the same client.",
            client.entry(),
            c.client
        ))
    } else if p.fingerprints.is_empty() {
        findings.push("No service fingerprint was visible.".to_owned())
    }
    if p.returned.len() > 1 || p.fingerprints.len() > 1 {
        findings
            .push("Multiple service signals. Review provider configuration and routing.".to_owned())
    }
    if let Some(b) = own {
        for (name, old) in &b.profile.parts {
            if !b.profile.thresholds.contains_key("ability")
                || name == "Numbers"
                || name.contains('/')
                || old.n == 0
            {
                continue;
            }
            if let Some(new) = p.parts.get(name)
                && new.n > 0
                && new.failed == 0
                && old.failed == 0
                && new.values[0] < old.values[0]
            {
                findings.push(format!(
                    "{name} score fell from {:.0}% to {:.0}%. Retest this task.",
                    old.values[0] * 100.,
                    new.values[0] * 100.
                ))
            }
        }
        if !p.fingerprints.is_empty()
            && !b.profile.fingerprints.is_empty()
            && p.fingerprints.keys().ne(b.profile.fingerprints.keys())
        {
            findings.push(
                "Service fingerprint changed. This alone does not establish a model change."
                    .to_owned(),
            )
        }
    }
    let status = if c.is_public() && usable {
        "Public ranking"
    } else if !usable {
        "Insufficient evidence"
    } else if own.is_none() {
        "Uncalibrated"
    } else if repeated {
        "Possible drift"
    } else if changed {
        "Retest needed"
    } else {
        "Consistent"
    };
    let onset = if changed {
        Some(prior["onset"].as_i64().unwrap_or(ts))
    } else {
        None
    };
    // Ambiguous distances cannot support a substitution warning.
    let nearest = ranking
        .first()
        .filter(|best| {
            ranking
                .get(1)
                .is_none_or(|second| best.distance.total < second.distance.total)
        })
        .map(|best| best.model.as_str());
    if repeated
        && own.is_some_and(|b| b.trusted)
        && !route.is_empty()
        && route != c.model
        && nearest == Some(route)
        && prior["nearest"] == route
        && prior["route"] == route
        && c.tier != "Quick"
    {
        findings.push(format!("Possible substitution. Two runs were closer to {route}. Verify with independent controls."));
    }
    if changed {
        findings.push("Retest under the same conditions. Sampling, proxy changes or model revisions can also explain this shift.".to_owned())
    }
    if status == "Consistent" && prior["deviation"] == true {
        findings.push("Recovered after a previous deviation.".into())
    }
    if c.tier == "Quick" {
        findings.push(
            "Preliminary number profile only. Use Standard or Deep for broader evidence.".into(),
        )
    }
    let mut data = json!({"deck":c.version(),"scorer":c.scorer(),"status":status,"baseline":own.map(|r|r.id),"referenceVersion":version,
        "references":refs.iter().map(|r|json!({"id":r.id,"model":r.model,"source":r.source,"holdout":r.holdout,"created":r.created,"threshold":r.threshold,"thresholds":r.profile.thresholds,"noise":r.profile.noise,"calibration":r.calibration,"trusted":r.trusted,"valid":r.profile.valid})).collect::<Vec<_>>(),
        "route":route,"nearest":nearest,"deviation":changed,"onset":onset,"recovery":if status=="Consistent" && prior["deviation"]==true{Some(ts)}else{None},
        "choices":deck::SHORT.iter().map(|&(id,_,choices)|(id,choices)).collect::<BTreeMap<_,_>>(), "candidates":ranking,"findings":findings,"distance":declared.map(|r|r.distance.total),"profile":p});
    if c.is_public() {
        if matches!(
            state.as_str(),
            "Complete" | "Imported" | "Insufficient evidence"
        ) {
            data["dubias"] = json!(public);
        }
    } else if c.tier == "Deep"
        && usable
        && let Some(reference) = own
    {
        data["equality"] = json!(equality::compare(p, reference));
    }
    db.execute(
        "INSERT INTO reports(run,ts,report) VALUES(?,?,?)",
        params![id, now(), encode(&data)?],
    )?;
    Ok(db.last_insert_rowid())
}

fn rows(db: &Connection, query: &str, bindings: impl rusqlite::Params) -> Result<Vec<Value>> {
    let mut stmt = db.prepare(query)?;
    stmt.query_map(bindings, |r| r.get::<_, String>(0))?
        .map(|row| Ok(serde_json::from_str(&row?)?))
        .collect()
}

// Old rows can predate required Swift fields. Keep the stored settings and
// exports intact, and never attribute a missing client to this app version.
pub(super) fn display_config(value: &mut Value) -> Result<Config> {
    let mut c: Config = serde_json::from_value(value.clone())
        .context("Cannot read the saved evaluation configuration.")?;
    for (key, label) in [
        ("entry", &mut c.entry),
        ("provider", &mut c.provider),
        ("origin", &mut c.origin),
        ("protocol", &mut c.protocol),
        ("model", &mut c.model),
        ("client", &mut c.client),
        ("context", &mut c.context),
        ("tools", &mut c.tools),
        ("tier", &mut c.tier),
    ] {
        if value.get(key).is_none() {
            *label = "Unknown".into();
        }
    }
    *value = serde_json::to_value(&c)?;
    Ok(c)
}

// Select the page before joining samples. Keep zero-sample runs and distinguish
// missing usage from measured zero, even when the sample payload has been cleared.
pub(super) fn history(
    db: &Connection,
    page: &str,
    bindings: impl rusqlite::Params,
) -> Result<Vec<Value>> {
    rows(db,&format!("WITH totals AS (
        SELECT r.id,count(s.run) AS n,sum(s.sent) AS sent,sum(s.received) AS received,
          sum(s.tokens) AS tokens,sum(s.usd) AS cost,count(s.run)-count(s.tokens) AS unknown
        FROM runs r LEFT JOIN samples s ON s.run=r.id
        WHERE r.id IN ({page}) GROUP BY r.id
      )
      SELECT json_object('id',r.id,'job',coalesce(r.job,0),'started',r.started,'finished',r.finished,'parent',coalesce(r.parent,0),
        'state',coalesce(r.state,'Unknown'),'config',json(r.cfg),'scope',coalesce(r.scope,''),'pruned',coalesce(r.pruned,0),
        'valid',coalesce(json_extract(profile,'$.valid'),0),'usable',coalesce(json_extract(profile,'$.usable'),0),
        'count',a.n,'latency',json_extract(profile,'$.latency'),'status',coalesce(json_extract(t.report,'$.status'),r.state,'Unknown'),
        'publicLeader',CASE WHEN json_extract(r.cfg,'$.tier')='Dubias' THEN json_extract(t.report,'$.dubias.top[0].model') END,
        'publicRank',CASE WHEN json_extract(r.cfg,'$.tier')='Dubias' THEN json_extract(t.report,'$.dubias.requestedRank') END,
        'route',coalesce(json_extract(t.report,'$.route'),''),'distance',json_extract(t.report,'$.distance'),
        'baseline',json_extract(t.report,'$.baseline'),'referenceVersion',json_extract(t.report,'$.referenceVersion'),
        'sent',coalesce(a.sent,0),'received',coalesce(a.received,0),
        'tokens',a.tokens,'cost',a.cost,'unknown',a.unknown)
      FROM totals a JOIN runs r ON r.id=a.id
      LEFT JOIN reports t INDEXED BY report_summary ON t.run=r.id AND t.id=(SELECT max(id) FROM reports WHERE run=r.id)
      ORDER BY r.started DESC,r.id DESC"),bindings)
}
pub(super) fn jobs(db: &Connection) -> Result<Vec<Value>> {
    let mut jobs=rows(db,"SELECT json_object('id',j.id,'config',json(j.cfg),'state',j.state,'reason',j.reason,'next',j.due,'remaining',j.left_count,
        'run',r.id,'checked',count(s.run),'tokens',sum(s.tokens),'unknown',count(s.run)-count(s.tokens))
        FROM jobs j LEFT JOIN runs r ON r.id=(SELECT max(id) FROM runs WHERE job=j.id AND (finished IS NULL OR (j.state IN ('Stopped','Interrupted') AND state!='Complete')))
        LEFT JOIN samples s ON s.run=r.id
        WHERE j.state IN ('Active','Paused','Cancelling','Interrupted','Stopped') GROUP BY j.id ORDER BY j.id DESC",[])?;
    for j in &mut jobs {
        let c = display_config(&mut j["config"])?;
        j["planned"] = json!(c.deck().len());
    }
    Ok(jobs)
}
pub(super) fn baselines(db: &Connection) -> Result<Vec<Value>> {
    rows(db,"SELECT json_object('id',id,'scope',scope,'model',model,'source',source,'holdout',holdout,'trusted',trusted,
        'created',created,'threshold',threshold,'calibration',calibration,
        'needsRecalibration',json_extract(profile,'$.scorer') IS NOT ?,
        'thresholds',json_extract(profile,'$.thresholds')) FROM baselines ORDER BY id DESC LIMIT 200",[SCORER])
}
pub(super) fn list(db: &Connection, q: &Value, limit: i64) -> Result<Value> {
    let mut runs = history(
        db,
        "SELECT id FROM runs WHERE started>=?1 AND started<?2
          AND (?3='' OR instr(lower(concat_ws(' ',model,json_extract(cfg,'$.entry'),json_extract(cfg,'$.provider'),json_extract(cfg,'$.origin'))),lower(?3))>0)
         ORDER BY started DESC,id DESC LIMIT ?5 OFFSET ?4",
        params![q["start"].as_i64().unwrap_or(0),
        q["end"].as_i64().unwrap_or(i64::MAX),
        q["search"].as_str().unwrap_or(""),
        q["offset"].as_i64().unwrap_or(0),limit],
    )?;
    for run in &mut runs {
        display_config(&mut run["config"])?;
    }
    let jobs = jobs(db)?;
    let baselines = baselines(db)?;
    let days: i64 = db.query_row("SELECT days FROM preferences", [], |r| r.get(0))?;
    Ok(
        json!({"runs":runs,"jobs":jobs,"baselines":baselines,"dubiasModels":dubias::model_count(),"days":days,"client":env!("CARGO_PKG_VERSION"),"deck":VERSION}),
    )
}
pub(super) fn detail(db: &Connection, q: &Value, export: bool) -> Result<Value> {
    let id = get_id(q)?;
    let start = q["start"].as_i64().unwrap_or(0);
    let end = q["end"].as_i64().unwrap_or(i64::MAX);
    let mut run = history(db, "SELECT id FROM runs WHERE id=?", [id])?
        .pop()
        .context("Run not found.")?;
    if !export {
        display_config(&mut run["config"])?;
    }
    let reports = rows(
        db,
        "SELECT json_object('id',id,'created',ts,'result',json(report)) FROM reports
         WHERE run=? AND ts IS NOT NULL AND json_type(report,'$.status')='text' ORDER BY id DESC",
        [id],
    )?;
    let mut details = vec![];
    if run["pruned"] != 1 {
        for s in samples(db, id)? {
            let mut v = json!(s);
            v.as_object_mut().unwrap().remove("numberDigest");
            v.as_object_mut().unwrap().remove("pending");
            if !export {
                v.as_object_mut().unwrap().remove("feature");
            }
            details.push(v);
        }
    }
    let controls=rows(db,"SELECT json_object('id',id,'started',started) FROM runs WHERE scope=? AND model=? AND id!=?
      AND pruned=0 AND id NOT IN (SELECT run FROM controls) AND state IN ('Complete','Imported') AND json_extract(profile,'$.usable')=1
      AND json_extract(profile,'$.scorer')=? AND json_extract(profile,'$.digest') != (SELECT json_extract(profile,'$.digest') FROM runs WHERE id=?3)
      ORDER BY started DESC LIMIT 100",
       params![run["scope"].as_str(),run["config"]["model"].as_str(),id,SCORER])?;
    let trend=rows(db,"SELECT json_object('id',r.id,'started',r.started,'route',json_extract(t.report,'$.route'),'status',json_extract(report,'$.status'),
        'distance',json_extract(report,'$.distance'),'baseline',json_extract(report,'$.baseline'),
        'version',json_extract(t.report,'$.referenceVersion'),'valid',json_extract(r.profile,'$.valid'),'latency',json_extract(r.profile,'$.latency'))
      FROM runs r JOIN reports t INDEXED BY report_summary ON t.run=r.id AND t.id=(SELECT max(id) FROM reports WHERE run=r.id)
      WHERE scope=? AND model=? AND r.id NOT IN (SELECT run FROM controls) AND r.started>=? AND r.started<?
      AND json_type(t.report,'$.status')='text' AND json_type(t.report,'$.route')='text'
      AND json_type(t.report,'$.referenceVersion')='integer' AND json_type(r.profile,'$.valid')='integer'
      ORDER BY started DESC LIMIT 200",params![run["scope"].as_str(),run["config"]["model"].as_str(),start,end])?;
    let mut groups = BTreeMap::new();
    let mut unknown = 0;
    if let Some(last) = reports.first() {
        for p in &trend {
            if p["version"] != last["result"]["referenceVersion"] {
                continue;
            }
            match p["route"].as_str().filter(|v| !v.is_empty()) {
                Some(model) => *groups.entry(model).or_insert(0) += 1,
                None => unknown += 1,
            }
        }
    }
    Ok(
        json!({"run":run,"reports":reports,"samples":details,"holdouts":controls,"trend":trend,
        "validation":validation(db,id,&run,&reports)?, "groups":groups,"unknown":unknown,"mixed":groups.len()>1}),
    )
}

// Lock the original prediction before revealing a control's known source.
// Subsequent rescoring must never rewrite the validation set.
pub(super) fn label(db: &Connection, q: &Value) -> Result<Value> {
    let id = get_id(q)?;
    let expected = q["expected"]
        .as_str()
        .context("Select the independently verified source.")?;
    let (report,raw):(i64,String)=db.query_row("SELECT id,report FROM reports WHERE run=? AND NOT EXISTS(SELECT 1 FROM baselines WHERE source=?1 OR holdout=?1) ORDER BY id LIMIT 1",[id],|r|Ok((r.get(0)?,r.get(1)?))).context("Training and calibration samples cannot be controls.")?;
    let v: Value = serde_json::from_str(&raw)?;
    let digest: Option<String> = db.query_row(
        "SELECT json_extract(profile,'$.digest') FROM runs WHERE id=?",
        [id],
        |r| r.get(0),
    )?;
    let digest = digest.context("Cannot verify independent evidence for this run.")?;
    ensure!(
        !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM baselines WHERE json_extract(profile,'$.digest')=?1
        OR json_extract(profile,'$.holdoutDigest')=?1)",
            [&digest],
            |r| r.get::<_, bool>(0)
        )?,
        "A control cannot reuse training or holdout evidence."
    );
    let trusted = |model: &Value| {
        v["references"].as_array().is_some_and(|a| {
            a.iter()
                .any(|b| b["trusted"] == true && &b["model"] == model)
        })
    };
    let declared: String = db.query_row("SELECT model FROM runs WHERE id=?", [id], |r| r.get(0))?;
    ensure!(
        trusted(&json!(declared)) && (expected.is_empty() || trusted(&json!(expected))),
        "The original report must have trusted references for the declared and known models."
    );
    db.execute(
        "INSERT INTO controls(run,report,expected) VALUES(?,?,?)",
        params![id, report, expected],
    )
    .context("A control label is already locked.")?;
    Ok(json!({"ok":true}))
}
fn validation(db: &Connection, id: i64, run: &Value, reports: &[Value]) -> Result<Value> {
    let expected: Option<String> = db
        .query_row("SELECT expected FROM controls WHERE run=?", [id], |r| {
            r.get(0)
        })
        .optional()?;
    let training: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM baselines WHERE source=?1 OR holdout=?1)",
        [id],
        |r| r.get(0),
    )?;
    let ver = reports
        .first()
        .and_then(|r| r["result"]["referenceVersion"].as_i64());
    let tests=rows(db,"SELECT json_object('expected',expected,'model',model,'route',json_extract(t.report,'$.route'))
        FROM controls c JOIN reports t INDEXED BY report_summary ON t.run=c.run AND t.id=c.report JOIN runs r ON c.run=r.id
        WHERE scope=? AND json_extract(t.report,'$.referenceVersion')=?", params![run["scope"].as_str(),ver])?;
    let (mut same, mut other, mut false_alerts, mut misses, mut unknown, mut outside) =
        (0, 0, 0, 0, 0, 0);
    let mut outside_matches = 0;
    for v in &tests {
        let classified = v["route"] != "";
        if !classified {
            unknown += 1;
        }
        if v["expected"] == "" {
            outside += 1;
            outside_matches += i32::from(classified);
            continue;
        }
        if !classified {
            continue;
        }
        if v["expected"] == v["model"] {
            same += 1;
            if v["route"] != v["model"] {
                false_alerts += 1
            }
        } else {
            other += 1;
            if v["route"] != v["expected"] {
                misses += 1
            }
        }
    }
    Ok(
        json!({"training":training,"expected":expected,"same":same,"other":other,"total":tests.len(),"falseAlerts":false_alerts,"misses":misses,"unknown":unknown,"outside":outside,"outsideMatches":outside_matches}),
    )
}
