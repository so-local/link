//! The security groups Link's boxes share, per region: `lnk-box` lets
//! SSH in from anywhere, for a box reached at its port 22;
//! `lnk-box-tunnel` lets nothing in, for a box reached only through
//! Systems Manager, whose agent calls out over HTTPS. Each is made the
//! first time a box needs it, marked as Link's by a tag ([`SHARED`]), and
//! deleted with the last box. One you made under the name is used while it
//! lets in no more, and is never deleted.
//!
//! One that lets in more, as when you serve a site from a box in it, is
//! left as it is, and the next box goes in a clean one beside it,
//! `lnk-box-2` and on, which later boxes share.

use anyhow::{bail, ensure};
use link_format::{Note, Prose, Report, Sentence, Value, WithinExt, aside, sentence};

use crate::cli::Aws;

/// The group of boxes reached at their port 22.
const GROUP: &str = "lnk-box";
/// The group of boxes reached only through the tunnel.
const TUNNEL_GROUP: &str = "lnk-box-tunnel";

/// The tag a group Link made carries: only that one is Link's to change or
/// delete.
const SHARED: (&str, &str) = ("lnk-shared", "boxes");

/// The tag a group of Link's gets once Link has let SSH in to it, so one
/// with no rule since had it taken off, and isn't one a launch cut short
/// left.
const OPENED: (&str, &str) = ("lnk-ssh", "opened");

/// The most groups made again when other launches take their names.
pub(super) const TRIES: usize = 10;

/// A group of a name Link uses, as AWS says it is.
struct Group {
    id: String,
    name: String,
    /// Whether Link made it.
    links: bool,
    /// Whether Link has let SSH in to it ([`OPENED`]).
    opened: bool,
    /// What it lets in, as AWS writes it (`IpPermissions`).
    lets_in: Vec<serde_json::Value>,
}

impl Group {
    fn of(group: &serde_json::Value) -> Option<Group> {
        let list = |key: &str| group[key].as_array().cloned().unwrap_or_default();
        let tags = list("Tags");
        let has = |(key, value): (&str, &str)| {
            tags.iter()
                .any(|tag| tag["Key"] == key && tag["Value"] == value)
        };
        Some(Group {
            id: group["GroupId"].as_str()?.to_string(),
            name: group["GroupName"].as_str()?.to_string(),
            links: has(SHARED),
            opened: has(OPENED),
            lets_in: list("IpPermissions"),
        })
    }

    /// Whether it lets in nothing but SSH, from wherever its rules say.
    fn only_ssh(&self) -> bool {
        self.lets_in.iter().all(|rule| {
            rule["IpProtocol"] == "tcp" && rule["FromPort"] == 22 && rule["ToPort"] == 22
        })
    }

    /// Whether a box can go in it: SSH alone gets in, or nothing for a box
    /// reached through the tunnel. One of Link's without its SSH rule goes
    /// too: it gets the rule, or keeps none if a person took it off
    /// ([`Aws::security_group`]).
    fn takes_boxes(&self, tunnel: bool) -> bool {
        match tunnel {
            true => self.lets_in.is_empty(),
            false => self.only_ssh() && (self.links || !self.lets_in.is_empty()),
        }
    }
}

impl Aws {
    pub(super) fn default_vpc(&self) -> anyhow::Result<String> {
        let vpcs = self.cli.json(&[
            "ec2",
            "describe-vpcs",
            "--filters",
            "Name=isDefault,Values=true",
        ])?;
        match vpcs["Vpcs"][0]["VpcId"].as_str() {
            Some(vpc) => Ok(vpc.to_string()),
            None => bail!(
                "this AWS account has no default VPC in {}, which boxes go in \
                 (aws ec2 create-default-vpc makes one)",
                self.region
            ),
        }
    }

    /// The groups there under a name Link uses, `base` or a numbered one
    /// beside it, in their order.
    fn find_groups(&self, bases: &[&str], vpc: &str) -> anyhow::Result<Vec<Group>> {
        let answer = self.cli.json(&[
            "ec2",
            "describe-security-groups",
            "--filters",
            &format!("Name=group-name,Values={GROUP},{GROUP}-*"),
            &format!("Name=vpc-id,Values={vpc}"),
        ])?;
        let groups = answer["SecurityGroups"].as_array();
        let mut found: Vec<_> = groups
            .into_iter()
            .flatten()
            .filter_map(Group::of)
            .filter_map(|group| {
                let place = |(at, base): (usize, &&str)| Some((at, number(&group.name, base)?));
                let order = bases.iter().enumerate().find_map(place)?;
                Some((order, group))
            })
            .collect();
        found.sort_by_key(|(order, _)| *order);
        Ok(found.into_iter().map(|(_, group)| group).collect())
    }

    /// The security group a box gets, made the first time: one letting
    /// SSH in, or, for a box reached only through the tunnel, one letting
    /// nothing in. One there that lets in more is left as it is, said, and
    /// a clean one beside it is used. One of Link's whose rule a person took
    /// off stays closed, said with what lets them in.
    pub(super) fn security_group(&self, tunnel: bool) -> anyhow::Result<String> {
        let base = if tunnel { TUNNEL_GROUP } else { GROUP };
        let vpc = self.default_vpc()?;
        for _ in 0..TRIES {
            let found = self.find_groups(&[base], &vpc)?;
            let clean = found.iter().find(|group| group.takes_boxes(tunnel));
            let (group, name) = match clean {
                Some(group) => (group.id.clone(), group.name.clone()),
                None => {
                    let free = |name: &String| found.iter().all(|group| group.name != *name);
                    let name = (1..)
                        .map(|n| numbered(base, n))
                        .find(free)
                        .expect("a free name");
                    match self.make_group(&name, &vpc, tunnel) {
                        // Another launch's now: looked for again.
                        Err(err) if made_meanwhile(&err) => continue,
                        made => (made?, name),
                    }
                }
            };
            if !tunnel {
                let bare = clean.is_none_or(|group| group.lets_in.is_empty());
                let opened = clean.is_some_and(|group| group.opened);
                if bare && opened {
                    self.say_closed(&name, &group);
                } else if bare {
                    match self.let_ssh_in(&group) {
                        // The last box's cleanup took it: looked for again.
                        Err(err) if deleted_meanwhile(&err) => continue,
                        let_in => let_in?,
                    }
                }
                if !opened && clean.is_none_or(|group| group.links) {
                    self.mark_opened(&name, &group);
                }
            }
            if let Some(first) = found.first().filter(|first| first.id != group) {
                aside(Note(sentence!(
                    "The security group {} ({}) isn't as Link makes it, so it's left as it is, and this box goes in {}.",
                    Value::from(first.name.clone()),
                    Value::from(first.id.clone()),
                    Value::from(name)
                )));
            }
            return Ok(group);
        }
        bail!("AWS said the security group exists, then didn't list it")
    }

    /// The security group `name`, made and marked as Link's: its ID.
    fn make_group(&self, name: &str, vpc: &str, tunnel: bool) -> anyhow::Result<String> {
        let mark = format!(
            "ResourceType=security-group,Tags=[{{Key={},Value={}}}]",
            SHARED.0, SHARED.1
        );
        let made = self.cli.json(&[
            "ec2",
            "create-security-group",
            "--group-name",
            name,
            "--description",
            if tunnel {
                "Link boxes: nothing in, SSH over Systems Manager (lnk box)"
            } else {
                "Link boxes: SSH in (lnk box)"
            },
            "--vpc-id",
            vpc,
            "--tag-specifications",
            &mark,
        ])?;
        let group = made["GroupId"]
            .as_str()
            .within("AWS didn't say which security group it made")?
            .to_string();
        ensure!(!group.is_empty(), "no security group");
        Ok(group)
    }

    /// SSH let in to `group` from anywhere, once.
    fn let_ssh_in(&self, group: &str) -> anyhow::Result<()> {
        let added = self.cli.run(&[
            "ec2",
            "authorize-security-group-ingress",
            "--group-id",
            group,
            "--protocol",
            "tcp",
            "--port",
            "22",
            "--cidr",
            "0.0.0.0/0",
        ]);
        match added {
            // Another launch added it meanwhile.
            Err(err) if format!("{err:#}").contains("InvalidPermission.Duplicate") => Ok(()),
            added => added.map(drop),
        }
    }

    /// Says group `id`, called `name`, lets no SSH in since a person took
    /// its rule off, and what lets them in.
    fn say_closed(&self, name: &str, id: &str) {
        aside(Report::warning(sentence!(
            "The security group {} ({}) lets no SSH in, since its rule was taken off, and Link leaves it so.",
            Value::from(name.to_string()),
            Value::from(id.to_string())
        ))
        .why(Prose::from(Sentence::adopt(&format!(
            "This box can't be reached at its port 22 until a rule lets you in: aws ec2 \
             authorize-security-group-ingress --region {} --group-id {id} --protocol tcp --port 22 \
             --cidr <your address>/32 adds one. A box made with LNK_BOX_SSH=tunnel needs none.",
            self.region
        )))));
    }

    /// Marks group `id` of Link's, called `name`, as one Link let SSH in to
    /// ([`OPENED`]). The box can go on without the mark, so a failure is
    /// said, and the next box's launch marks it.
    fn mark_opened(&self, name: &str, id: &str) {
        let tag = format!("Key={},Value={}", OPENED.0, OPENED.1);
        let marked = self
            .cli
            .run(&["ec2", "create-tags", "--resources", id, "--tags", &tag]);
        if let Err(err) = marked {
            aside(link_cloud_contract::warned(
                sentence!(
                    "The security group {} ({}) couldn't be marked as opened by Link, so the next box would let SSH in again if you take its rule off.",
                    Value::from(name.to_string()),
                    Value::from(id.to_string())
                ),
                err,
            ));
        }
    }

    /// Deletes every group Link made, once no box is left. One AWS keeps,
    /// since a machine of yours is in it, keeps no other.
    pub(super) fn delete_groups(&self) -> anyhow::Result<()> {
        let vpc = self.default_vpc()?;
        let mut kept = Vec::new();
        for group in self.find_groups(&[GROUP, TUNNEL_GROUP], &vpc)? {
            if !group.links {
                continue;
            }
            let deleting = ["ec2", "delete-security-group", "--group-id", &group.id];
            if let Err(err) = self.cli.run(&deleting) {
                kept.push(format!("{} ({}): {err:#}", group.name, group.id));
            }
        }
        ensure!(
            kept.is_empty(),
            "not every security group of Link's could be deleted: {}",
            kept.join("; ")
        );
        Ok(())
    }
}

/// Whether AWS said the group asked for is there no more, as when the last
/// box's cleanup deleted it meanwhile.
pub(super) fn deleted_meanwhile(err: &anyhow::Error) -> bool {
    format!("{err:#}").contains("(InvalidGroup.NotFound)")
}

/// The `n`th group of `base`'s name: `lnk-box`, then `lnk-box-2` and on.
fn numbered(base: &str, n: u32) -> String {
    match n {
        1 => base.to_string(),
        n => format!("{base}-{n}"),
    }
}

/// Which of `base`'s groups `name` is ([`numbered`]), if it's one.
fn number(name: &str, base: &str) -> Option<u32> {
    let rest = name.strip_prefix(base)?;
    let n = match rest.strip_prefix('-') {
        None => 1,
        Some(n) => n.parse().unwrap_or_default(),
    };
    (n > 0 && numbered(base, n) == name).then_some(n)
}

/// Whether making a group failed because another launch made it at the
/// same time: boxes made at once each find no group and make it, and all
/// but the first are told it's a duplicate, so each uses the one made.
fn made_meanwhile(err: &anyhow::Error) -> bool {
    format!("{err:#}").contains("InvalidGroup.Duplicate")
}

#[cfg(test)]
mod tests {
    /// Only a group's own numbered names are its own.
    #[test]
    fn a_numbered_group_is_its_bases() {
        let of = |name| super::number(name, super::GROUP);
        assert_eq!((of("lnk-box"), of("lnk-box-2")), (Some(1), Some(2)));
        for other in [
            "lnk-box-tunnel",
            "lnk-box-tunnel-2",
            "lnk-box-1",
            "lnk-box-02",
            "lnk-boxes",
        ] {
            assert_eq!(of(other), None, "{other}");
        }
    }

    /// A group another launch made meanwhile is the one to use; any other
    /// failure isn't.
    #[test]
    fn a_group_made_meanwhile_is_used() {
        let duplicate = anyhow::anyhow!(
            "aws: [ERROR]: An error occurred (InvalidGroup.Duplicate) when calling the \
             CreateSecurityGroup operation: The security group 'lnk-box-tunnel' already \
             exists for VPC 'vpc-0ef4c6325982249bb'."
        );
        assert!(super::made_meanwhile(&duplicate));
        let denied = anyhow::anyhow!("An error occurred (UnauthorizedOperation)");
        assert!(!super::made_meanwhile(&denied));
    }
}
