use chrono::{Duration as ChronoDuration, Utc};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::db::Database;
use crate::error::{AuraError, AuraResult};

const MAX_ARGUMENT_BYTES: usize = 1024 * 1024;
const MAX_EXPIRY_SECONDS: i64 = 24 * 60 * 60;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalRisk { ReadOnly, ModifyLocal, Destructive, ExternalComm, SystemSensitive }
impl ApprovalRisk {
    pub fn as_str(self)-> &'static str {
        match self { Self::ReadOnly=>"read_only",Self::ModifyLocal=>"modify_local",Self::Destructive=>"destructive",Self::ExternalComm=>"external_comm",Self::SystemSensitive=>"system_sensitive" }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalStatus { Pending, Approved, Rejected, Executed, Expired, Cancelled }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Approval {
    pub id:String,
    pub task_id:Option<String>,
    pub conversation_id:Option<String>,
    pub run_id:Option<String>,
    pub step_index:u32,
    pub tool_id:String,
    pub args_json:String,
    pub args_sha256:String,
    pub reason:String,
    pub risk_level:ApprovalRisk,
    pub status:ApprovalStatus,
    pub result_summary:Option<String>,
    pub created_at:String,
    pub resolved_at:Option<String>,
    pub expires_at:String,
}

#[derive(Debug, Clone)]
pub struct NewApproval {
    pub task_id:Option<String>,
    pub conversation_id:Option<String>,
    pub run_id:String,
    pub step_index:u32,
    pub tool_id:String,
    pub arguments:Value,
    pub reason:String,
    pub risk_level:ApprovalRisk,
    pub expires_in_seconds:i64,
}

pub struct ApprovalManager;
impl ApprovalManager {
    pub fn create(db:&Database, request:NewApproval)->AuraResult<Approval>{
        let run_id=valid_text(&request.run_id,128,"run identifier")?;
        let tool_id=valid_tool(&request.tool_id)?;
        let reason=valid_text(&request.reason,1000,"approval reason")?;
        if request.expires_in_seconds<1 || request.expires_in_seconds>MAX_EXPIRY_SECONDS {
            return Err(AuraError::Validation("Approval expiry must be between 1 second and 24 hours.".into()));
        }
        valid_optional_id(request.task_id.as_deref())?;
        valid_optional_id(request.conversation_id.as_deref())?;
        let args_json=serde_json::to_string(&request.arguments)?;
        if !request.arguments.is_object() || args_json.len()>MAX_ARGUMENT_BYTES {
            return Err(AuraError::Validation("Tool arguments must be a JSON object no larger than 1 MiB.".into()));
        }
        let now=Utc::now();
        let item=Approval{
            id:uuid::Uuid::new_v4().to_string(),
            task_id:request.task_id,conversation_id:request.conversation_id,run_id:Some(run_id),
            step_index:request.step_index,tool_id,args_sha256:hash(&args_json),args_json,
            reason,risk_level:request.risk_level,status:ApprovalStatus::Pending,result_summary:None,
            created_at:now.to_rfc3339(),
            resolved_at:None,
            expires_at:(now+ChronoDuration::seconds(request.expires_in_seconds)).to_rfc3339(),
        };
        db.with_conn(|conn|{
            conn.execute(
                "INSERT INTO approvals (id,task_id,conversation_id,run_id,step_index,tool_id,args_json,args_sha256,reason,risk_level,status,created_at,expires_at) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'pending',?11,?12)",
                params![item.id,item.task_id,item.conversation_id,item.run_id,item.step_index,item.tool_id,item.args_json,item.args_sha256,item.reason,item.risk_level.as_str(),item.created_at,item.expires_at],
            )?;
            Ok(item)
        })
    }

    /// Call only from an explicit user approval interaction; never accept a frontend-supplied status.
    pub fn approve(db:&Database,id:&str)->AuraResult<Approval>{Self::resolve(db,id,"approved")}
    pub fn reject(db:&Database,id:&str)->AuraResult<Approval>{Self::resolve(db,id,"rejected")}

    fn resolve(db:&Database,id:&str,target:&str)->AuraResult<Approval>{
        let id=valid_id(id)?;let now=Utc::now().to_rfc3339();
        db.with_conn(|conn|{
            let changed=conn.execute(
                "UPDATE approvals SET status=?1,resolved_at=?2 WHERE id=?3 AND status='pending' AND expires_at>?2",
                params![target,now,id],
            )?;
            if changed==1{return load(conn,id);}
            expire_one(conn,id,&now)?;
            let item=load(conn,id)?;
            match item.status {
                ApprovalStatus::Pending=>Err(AuraError::PermissionDenied("Approval is not available for resolution.".into())),
                ApprovalStatus::Expired=>Err(AuraError::Timeout("Approval request expired.".into())),
                _=>Err(AuraError::PermissionDenied("Approval request has already been resolved.".into())),
            }
        })
    }

    /// Atomic single-use consumption, bound to the exact tool ID and serialized argument bytes.
    pub fn consume(db:&Database,id:&str,tool_id:&str,arguments:&Value)->AuraResult<Approval>{
        let id=valid_id(id)?;let tool_id=valid_tool(tool_id)?;
        let args_json=serde_json::to_string(arguments)?;
        if !arguments.is_object() || args_json.len()>MAX_ARGUMENT_BYTES {
            return Err(AuraError::Validation("Tool arguments must be a JSON object no larger than 1 MiB.".into()));
        }
        let digest=hash(&args_json);let now=Utc::now().to_rfc3339();
        db.with_conn(|conn|{
            let changed=conn.execute(
                "UPDATE approvals SET status='executed',resolved_at=?1 \
                 WHERE id=?2 AND status='approved' AND expires_at>?1 AND tool_id=?3 AND args_json=?4 AND args_sha256=?5",
                params![now,id,tool_id,args_json,digest],
            )?;
            if changed==1{return load(conn,id);}
            expire_one(conn,id,&now)?;
            let item=load(conn,id)?;
            match item.status {
                ApprovalStatus::Approved if item.tool_id!=tool_id || item.args_json!=args_json || item.args_sha256!=digest =>
                    Err(AuraError::PermissionDenied("Approval does not match the requested tool arguments.".into())),
                ApprovalStatus::Approved|ApprovalStatus::Expired=>Err(AuraError::Timeout("Approval request expired.".into())),
                ApprovalStatus::Executed=>Err(AuraError::PermissionDenied("Approval has already been consumed.".into())),
                ApprovalStatus::Pending=>Err(AuraError::ApprovalRequired("Approval has not been granted.".into())),
                ApprovalStatus::Rejected|ApprovalStatus::Cancelled=>Err(AuraError::PermissionDenied("Approval was not granted.".into())),
            }
        })
    }

    pub fn get(db:&Database,id:&str)->AuraResult<Approval>{
        let id=valid_id(id)?;db.with_conn(|conn|load(conn,id))
    }

    pub fn list_pending(db:&Database,limit:usize)->AuraResult<Vec<Approval>>{
        if !(1..=100).contains(&limit){return Err(AuraError::Validation("Approval list limit must be between 1 and 100.".into()));}
        db.with_conn(|conn|{
            let now=Utc::now().to_rfc3339();
            let mut stmt=conn.prepare(
                "SELECT id FROM approvals WHERE status='pending' AND expires_at>?1 ORDER BY created_at ASC LIMIT ?2"
            )?;
            let ids=stmt.query_map(params![now,limit as i64],|r|r.get::<_,String>(0))?
                .collect::<Result<Vec<_>,_>>()?;
            drop(stmt);
            ids.iter().map(|id|load(conn,id)).collect()
        })
    }

    pub fn expire_pending(db:&Database)->AuraResult<usize>{
        let now=Utc::now().to_rfc3339();
        db.with_conn(|conn|conn.execute(
            "UPDATE approvals SET status='expired',resolved_at=?1 WHERE status IN ('pending','approved') AND expires_at<=?1",
            [&now],
        ).map_err(AuraError::from))
    }

    pub fn cancel(db:&Database,id:&str)->AuraResult<Approval>{
        let id=valid_id(id)?;let now=Utc::now().to_rfc3339();
        db.with_conn(|conn|{
            let changed=conn.execute(
                "UPDATE approvals SET status='cancelled',resolved_at=?1 WHERE id=?2 AND status IN ('pending','approved') AND expires_at>?1",
                params![now,id],
            )?;
            if changed==1{return load(conn,id);}
            expire_one(conn,id,&now)?;
            let item=load(conn,id)?;
            Err(if item.status==ApprovalStatus::Expired {
                AuraError::Timeout("Approval request expired.".into())
            } else { AuraError::PermissionDenied("Approval cannot be cancelled in its current state.".into()) })
        })
    }
}

fn valid_text(value:&str,max:usize,label:&str)->AuraResult<String>{
    let v=value.trim();
    if v.is_empty()||v.len()>max||v.chars().any(char::is_control){return Err(AuraError::Validation(format!("Invalid {label}.")));}
    Ok(v.to_owned())
}
fn valid_tool(value:&str)->AuraResult<String>{
    let v=valid_text(value,128,"tool identifier")?;
    if !v.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||matches!(b,b'.'|b'_'|b'-')) {
        return Err(AuraError::Validation("Invalid tool identifier.".into()));
    }
    Ok(v)
}
fn valid_id(value:&str)->AuraResult<&str>{
    let v=value.trim();
    if uuid::Uuid::parse_str(v).is_err(){return Err(AuraError::Validation("Invalid approval identifier.".into()));}
    Ok(v)
}
fn valid_optional_id(value:Option<&str>)->AuraResult<()>{
    if let Some(v)=value{valid_text(v,128,"related identifier")?;}Ok(())
}
fn hash(serialized:&str)->String{Sha256::digest(serialized.as_bytes()).iter().map(|byte|format!("{byte:02x}")).collect::<Vec<_>>().join("")}
fn expire_one(conn:&rusqlite::Connection,id:&str,now:&str)->AuraResult<()>{
    conn.execute("UPDATE approvals SET status='expired',resolved_at=?1 WHERE id=?2 AND status IN ('pending','approved') AND expires_at<=?1",params![now,id])?;Ok(())
}
fn load(conn:&rusqlite::Connection,id:&str)->AuraResult<Approval>{
    conn.query_row(
        "SELECT id,task_id,conversation_id,run_id,step_index,tool_id,args_json,args_sha256,reason,risk_level,status,result_summary,created_at,resolved_at,expires_at FROM approvals WHERE id=?1",
        [id],
        |r|{
            let args_json:String=r.get(6)?;
            let args_sha256:String=r.get(7)?;
            if args_sha256.len()!=64 || !args_sha256.bytes().all(|b|b.is_ascii_hexdigit()) || hash(&args_json)!=args_sha256 { return Err(rusqlite::Error::InvalidQuery); }
            let risk:String=r.get(9)?;let status:String=r.get(10)?;
            let risk_level=match risk.as_str(){"read_only"=>ApprovalRisk::ReadOnly,"modify_local"=>ApprovalRisk::ModifyLocal,"destructive"=>ApprovalRisk::Destructive,"external_comm"=>ApprovalRisk::ExternalComm,"system_sensitive"=>ApprovalRisk::SystemSensitive,_=>return Err(rusqlite::Error::InvalidQuery)};
            let status=match status.as_str(){"pending"=>ApprovalStatus::Pending,"approved"=>ApprovalStatus::Approved,"rejected"=>ApprovalStatus::Rejected,"executed"=>ApprovalStatus::Executed,"expired"=>ApprovalStatus::Expired,"cancelled"=>ApprovalStatus::Cancelled,_=>return Err(rusqlite::Error::InvalidQuery)};
            Ok(Approval{id:r.get(0)?,task_id:r.get(1)?,conversation_id:r.get(2)?,run_id:r.get(3)?,step_index:r.get(4)?,tool_id:r.get(5)?,args_json,args_sha256,reason:r.get(8)?,risk_level,status,result_summary:r.get(11)?,created_at:r.get(12)?,resolved_at:r.get(13)?,expires_at:r.get(14)?})
        },
    ).optional()?.ok_or_else(||AuraError::NotFound("Approval request not found.".into()))
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::{path::PathBuf,thread,sync::{Arc,Barrier}};
    fn db()->(Database,PathBuf){let p=std::env::temp_dir().join(format!("aura_approval_{}.db",uuid::Uuid::new_v4()));(Database::open_at(&p).unwrap(),p)}
    fn clean(p:&PathBuf){let _=std::fs::remove_file(p);let _=std::fs::remove_file(p.with_extension("db-wal"));let _=std::fs::remove_file(p.with_extension("db-shm"));}
    fn request()->NewApproval{NewApproval{task_id:None,conversation_id:None,run_id:"run-1".into(),step_index:0,tool_id:"files.organize".into(),arguments:serde_json::json!({"from":"a.txt","to":"archive/a.txt"}),reason:"Move selected file".into(),risk_level:ApprovalRisk::Destructive,expires_in_seconds:300}}
    #[test]
    fn explicit_approval_and_single_use_consumption(){
        let (db,p)=db();let a=ApprovalManager::create(&db,request()).unwrap();
        assert_eq!(a.status,ApprovalStatus::Pending);assert_eq!(a.args_sha256.len(),64);
        assert_eq!(ApprovalManager::list_pending(&db,10).unwrap().len(),1);
        assert!(ApprovalManager::list_pending(&db,0).is_err());
        assert_eq!(ApprovalManager::approve(&db,&a.id).unwrap().status,ApprovalStatus::Approved);
        assert!(ApprovalManager::list_pending(&db,10).unwrap().is_empty());
        let done=ApprovalManager::consume(&db,&a.id,"files.organize",&serde_json::json!({"from":"a.txt","to":"archive/a.txt"})).unwrap();
        assert_eq!(done.status,ApprovalStatus::Executed);
        assert!(ApprovalManager::consume(&db,&a.id,"files.organize",&serde_json::json!({"from":"a.txt","to":"archive/a.txt"})).is_err());
        drop(db);clean(&p);
    }
    #[test]
    fn mismatched_arguments_and_invalid_requests_are_rejected(){
        let (db,p)=db();let a=ApprovalManager::create(&db,request()).unwrap();ApprovalManager::approve(&db,&a.id).unwrap();
        assert!(ApprovalManager::consume(&db,&a.id,"files.organize",&serde_json::json!({"from":"a.txt","to":"elsewhere"})).is_err());
        assert!(ApprovalManager::consume(&db,&a.id,"system.disk_usage",&serde_json::json!({"from":"a.txt","to":"archive/a.txt"})).is_err());
        let mut bad=request();bad.tool_id="Files.Organize".into();assert!(ApprovalManager::create(&db,bad).is_err());
        let mut bad=request();bad.expires_in_seconds=0;assert!(ApprovalManager::create(&db,bad).is_err());
        let mut bad=request();bad.arguments=serde_json::json!(["not","object"]);assert!(ApprovalManager::create(&db,bad).is_err());
        drop(db);clean(&p);
    }
    #[test]
    fn rejection_expiry_and_cancellation_block_execution(){
        let (db,p)=db();let rejected=ApprovalManager::create(&db,request()).unwrap();
        assert_eq!(ApprovalManager::reject(&db,&rejected.id).unwrap().status,ApprovalStatus::Rejected);
        assert!(ApprovalManager::consume(&db,&rejected.id,"files.organize",&serde_json::json!({"from":"a.txt","to":"archive/a.txt"})).is_err());
        let expired=ApprovalManager::create(&db,request()).unwrap();
        db.with_conn(|c|{c.execute("UPDATE approvals SET expires_at=?1 WHERE id=?2",params![(Utc::now()-ChronoDuration::seconds(2)).to_rfc3339(),expired.id])?;Ok(())}).unwrap();
        assert!(ApprovalManager::approve(&db,&expired.id).is_err());
        assert_eq!(ApprovalManager::get(&db,&expired.id).unwrap().status,ApprovalStatus::Expired);
        let cancelled=ApprovalManager::create(&db,request()).unwrap();
        assert_eq!(ApprovalManager::cancel(&db,&cancelled.id).unwrap().status,ApprovalStatus::Cancelled);
        drop(db);clean(&p);
    }
    #[test]
    fn concurrent_consumption_allows_exactly_one_winner(){
        let (db,p)=db();let a=ApprovalManager::create(&db,request()).unwrap();ApprovalManager::approve(&db,&a.id).unwrap();
        let shared=Arc::new(db);let barrier=Arc::new(Barrier::new(3));let mut workers=Vec::new();
        for _ in 0..2{let d=Arc::clone(&shared);let b=Arc::clone(&barrier);let id=a.id.clone();workers.push(thread::spawn(move||{b.wait();ApprovalManager::consume(&d,&id,"files.organize",&serde_json::json!({"from":"a.txt","to":"archive/a.txt"})).is_ok()}));}
        barrier.wait();let mut wins=0;for worker in workers{if worker.join().unwrap(){wins+=1;}}
        assert_eq!(wins,1);assert_eq!(ApprovalManager::get(&shared,&a.id).unwrap().status,ApprovalStatus::Executed);
        drop(shared);clean(&p);
    }
    #[test]
    fn rejects_malformed_ids_and_corrupt_stored_hashes(){
        let (db,p)=db();
        assert!(ApprovalManager::get(&db,"not-a-uuid").is_err());
        let a=ApprovalManager::create(&db,request()).unwrap();
        db.with_conn(|c|{c.execute("UPDATE approvals SET args_sha256=?1 WHERE id=?2",params!["z".repeat(64),a.id])?;Ok(())}).unwrap();
        assert!(ApprovalManager::get(&db,&a.id).is_err());
        drop(db);clean(&p);
    }
    #[test]
    fn expiry_sweeper_is_idempotent(){
        let (db,p)=db();let a=ApprovalManager::create(&db,request()).unwrap();
        db.with_conn(|c|{c.execute("UPDATE approvals SET expires_at=?1 WHERE id=?2",params![(Utc::now()-ChronoDuration::seconds(2)).to_rfc3339(),a.id])?;Ok(())}).unwrap();
        assert_eq!(ApprovalManager::expire_pending(&db).unwrap(),1);assert_eq!(ApprovalManager::expire_pending(&db).unwrap(),0);
        assert_eq!(ApprovalManager::get(&db,&a.id).unwrap().status,ApprovalStatus::Expired);
        drop(db);clean(&p);
    }
}
