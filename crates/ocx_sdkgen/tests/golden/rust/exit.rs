// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 The OCX Authors

//! Exit codes, error categories and details, and the success checks that fail closed.

use super::types::{
    AttestationStatus, CapabilityStatus, ErrorCategory, ErrorDetail, ExitCode, ListingStatus, ScriptStatus, SlotStatus,
    SweptStatus,
};

impl ExitCode {
    /// Whether the process succeeded. Any other code, one the SDK does not know included, is a failure.
    #[must_use]
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Success)
    }

    /// The category of failure the code stands for.
    #[must_use]
    pub fn category(&self) -> Option<ErrorCategory> {
        match self {
            Self::Success | Self::Failure | Self::PendingWork => Some(ErrorCategory::Internal),
            Self::UsageError => Some(ErrorCategory::UsageError),
            Self::DataError => Some(ErrorCategory::DataError),
            Self::Unavailable => Some(ErrorCategory::Unavailable),
            Self::IoError => Some(ErrorCategory::IoError),
            Self::TempFail => Some(ErrorCategory::TempFail),
            Self::PermissionDenied | Self::PolicyBlocked => Some(ErrorCategory::PermissionDenied),
            Self::ConfigError => Some(ErrorCategory::ConfigError),
            Self::NotFound => Some(ErrorCategory::NotFound),
            Self::AuthError => Some(ErrorCategory::AuthError),
            Self::Unsupported => Some(ErrorCategory::Unsupported),
            _ => None,
        }
    }
}

impl ErrorDetail {
    /// The exit code a failure with this detail ships under.
    #[must_use]
    #[allow(clippy::too_many_lines, reason = "a table with one arm per entry")]
    pub fn exit_code(&self) -> Option<ExitCode> {
        match self {
            Self::ActivationFailed
            | Self::AnnounceFailed
            | Self::AnyPinProvenanceUnavailable
            | Self::ArchiveInternal
            | Self::BinScanFailed
            | Self::ClientInternal
            | Self::CompressionEngineInit
            | Self::DependencyPinResolutionFailed
            | Self::DependencyPinVerificationFailed
            | Self::DependencyRoutingFailed
            | Self::DependencySetupFailed
            | Self::ForgeClientBuild
            | Self::ForgeDecode
            | Self::ForgeFailed
            | Self::ForgeMissingField
            | Self::ForgeRequestEncode
            | Self::ForgeRequired
            | Self::ForgeStatus
            | Self::ForkBaseUnreachable
            | Self::ForkFieldMissing
            | Self::ForkNotReady
            | Self::ForkOwnerMismatch
            | Self::ForkParentAbsent
            | Self::ForkParentMismatch
            | Self::GitCommandFailed
            | Self::GitPushFailed
            | Self::IndexPathInvalid
            | Self::IndexSingleflightFailed
            | Self::IndexSourceFailed
            | Self::IndexTrustRootUnavailable
            | Self::Internal
            | Self::InternalPathInvalid
            | Self::LaunchSpawnFailed
            | Self::LayerLayoutFailed
            | Self::LayerNotStaged
            | Self::LibcLintScanFailed
            | Self::MalformedForkFullName
            | Self::MalformedPhysicalRepository
            | Self::ManagedConfigUpdateFailed
            | Self::MissingBaseRef
            | Self::MissingHeadRoot
            | Self::PackageInternal
            | Self::PackageTaskFailed
            | Self::PatchDiscoveryFailed
            | Self::ProjectLoadFailed
            | Self::ProjectManifestEditDiverged
            | Self::PushOptionRefused
            | Self::RecordInputsIncomplete
            | Self::RootDocumentMissingField
            | Self::RootDocumentNotObject
            | Self::RootDocumentParse
            | Self::SetupBootstrapFailed
            | Self::SingleflightAbandoned
            | Self::SingleflightFailed
            | Self::TaskPanicked
            | Self::UnknownCompareStatus
            | Self::UnyankTagNotCurated
            | Self::YankTagNotCurated
            | Self::YankUnyankOverlap => Some(ExitCode::Failure),
            Self::AgnosticPlatformLibcClaim
            | Self::AmbiguousHostPlatformManifest
            | Self::AnyPinNotAdvertisedAsAny
            | Self::ArchiveEntryCaseCollision
            | Self::ArchiveEntryEscape
            | Self::ArchiveExtractedNoEntries
            | Self::ArchiveExtractionCapExceeded
            | Self::ArchiveGnuSparseUnsupported
            | Self::ArchiveHardLinkEscape
            | Self::ArchiveSymlinkEscape
            | Self::ArchiveTarInvalid
            | Self::ArchiveUnsupportedFormat
            | Self::ArchiveZipInvalid
            | Self::ArtifactNotAPackage
            | Self::AttestationBudgetExhausted
            | Self::AttestationPayloadTooLarge
            | Self::AttestationTooLarge
            | Self::BinScanUnsupportedHost
            | Self::BuilderMismatch
            | Self::BundleParseFailed
            | Self::CandidateLimitExhausted
            | Self::CertChainInvalid
            | Self::CertificateValidityWindow
            | Self::ClientSerialization
            | Self::CommandNotExecutable
            | Self::CommandNotFound
            | Self::CommandTrampolineRefused
            | Self::CommittedTagsDropped
            | Self::CompressionDecodeOnly
            | Self::CompressionUnknownFormat
            | Self::ConfigChainConflict
            | Self::ConfigDocumentInvalid
            | Self::CredentialHelperInvalidJson
            | Self::DeclaredBinaryNotExecutable
            | Self::DecompressionCapExceeded
            | Self::DependencyAmbiguousPlatform
            | Self::DependencyConflict
            | Self::DependencyDeclarationInvalid
            | Self::DependencyNoCompatiblePlatform
            | Self::DependencyPinnedToImageIndex
            | Self::DescDisappeared
            | Self::DigestMismatch
            | Self::DirectDigestPinInAnyTarget
            | Self::DispatchObjectDigestMismatch
            | Self::DocumentArtifactUnexpected
            | Self::DocumentTooLarge
            | Self::DuplicatePlatformKey
            | Self::EmptyPushSet
            | Self::EntryPointCollision
            | Self::ExportDirInvalid
            | Self::ExtraCaCertsInvalid
            | Self::ExtraCaCertsNotUtf8
            | Self::ExtraCaFileInvalid
            | Self::FeatureMismatch
            | Self::IndexCatalogRollback
            | Self::IndexDispatchDigestMismatch
            | Self::IndexSerialization
            | Self::IndexSignatureInvalid
            | Self::IntegrationKeyInvalid
            | Self::IntegrationTooLarge
            | Self::IntegrationsTooLarge
            | Self::InvalidBinaryName
            | Self::InvalidBooleanString
            | Self::InvalidBuildMetadata
            | Self::InvalidDigest
            | Self::InvalidEncoding
            | Self::InvalidIdentifier
            | Self::InvalidImageIndex
            | Self::InvalidLayerLayout
            | Self::InvalidListSeparator
            | Self::InvalidLogoContent
            | Self::InvalidManifest
            | Self::InvalidPlatform
            | Self::JsonSerialization
            | Self::KeyMalformed
            | Self::LauncherPathNotUtf8
            | Self::LauncherRecordRefused
            | Self::LauncherUnsafeCharacter
            | Self::LayerListInvalid
            | Self::LayerSizeExceeded
            | Self::LibcScanScopeModifier
            | Self::LibcScanScopeUnresolvable
            | Self::LinkPathOccupied
            | Self::ListSeparatorInvalid
            | Self::LockStale
            | Self::MalformedCatalogKey
            | Self::MalformedIndexDocument
            | Self::MalformedPhysicalRef
            | Self::MalformedRootDocument
            | Self::ManagedConfigEntryTooLarge
            | Self::ManagedConfigInvalidArchive
            | Self::ManagedConfigInvalidToml
            | Self::ManagedConfigLayerDigestMismatch
            | Self::ManagedConfigLayerSizeExceeded
            | Self::ManagedConfigMissingConfigToml
            | Self::ManagedConfigNoAnyPlatform
            | Self::ManagedConfigNoGzipLayer
            | Self::ManagedConfigUnexpectedManifest
            | Self::MetadataBlobTooLarge
            | Self::MissingListSeparator
            | Self::MultipleAttestations
            | Self::MultipleSignatures
            | Self::NestedImageIndex
            | Self::NonUtf8WireName
            | Self::NoncanonicalPlatformKey
            | Self::NotAManifest
            | Self::PackageAuthoringInvalid
            | Self::PackageSerialization
            | Self::PatchDescriptorInvalidJson
            | Self::PatchDescriptorTooLarge
            | Self::PatchDescriptorUnsupportedVersion
            | Self::PatchLayerDigestMismatch
            | Self::PatchLayerSizeExceeded
            | Self::PatchManifestDigestMismatch
            | Self::PatchRuleScriptFailed
            | Self::PatchSnapshotMalformed
            | Self::PatchSnapshotUnsupportedVersion
            | Self::PatchSubjectIncomplete
            | Self::PatchUnexpectedArtifactType
            | Self::PatchUnexpectedLayerMediaType
            | Self::PatchUnexpectedManifest
            | Self::PatchWrongLayerCount
            | Self::PathEscape
            | Self::PayloadTypeUnsupported
            | Self::PinDigestMismatch
            | Self::PinnedIdentifierMissingDigest
            | Self::PredicateNotJson
            | Self::PredicateTooLarge
            | Self::PredicateTypeMismatch
            | Self::ProjectDirNotAbsolute
            | Self::ProjectEnvPathSeparatorInValue
            | Self::PublishersInvalid
            | Self::PullRequestUnmergeable
            | Self::RekorInclusionProofAbsent
            | Self::RekorSetAbsentTsaPresent
            | Self::RekorSetInvalid
            | Self::RekorSetMalformed
            | Self::RepositoryEscapesIndexHome
            | Self::RepositoryMismatch
            | Self::ReservedEnvKey
            | Self::RootDocumentDigestMismatch
            | Self::RootNameMismatch
            | Self::RootReferencesUnwrittenObject
            | Self::RootRepositoryMismatch
            | Self::RuleSetInvalid
            | Self::SbomMediaTypeUnsupported
            | Self::SecretReferenceMalformed
            | Self::SelectionAmbiguous
            | Self::SelfReleaseUnparseable
            | Self::SelfVersionUnparseable
            | Self::SelfVersionUnreadable
            | Self::SeparatorEdgedListValue
            | Self::ShardCollision
            | Self::ShimClaimUnfulfilled
            | Self::ShimNameInvalid
            | Self::ShimNameNotClaimed
            | Self::ShimNamesNotEnumerable
            | Self::SignatureInvalid
            | Self::SimpleSigningClaimUnsupported
            | Self::StatementSubjectAbsent
            | Self::StatementSubjectMismatch
            | Self::StatementSubjectWeakAlgorithm
            | Self::StatementTypeUnsupported
            | Self::SubjectDigestMismatch
            | Self::SubjectDigestUnsupported
            | Self::TagNotAnImageIndex
            | Self::TemplateAmbiguousDependencyRef
            | Self::TemplateAmbiguousSelfEnvRef
            | Self::TemplateDisallowedToken
            | Self::TemplateModifierNotApplicable
            | Self::TemplateUndefinedSelfEnvRef
            | Self::TemplateUnknownDependencyRef
            | Self::TemplateUnknownField
            | Self::TemplateUnknownModifier
            | Self::TemplateUnknownToken
            | Self::TemplateValueTooLarge
            | Self::TooManyAttestations
            | Self::TransparencyBodyMismatch
            | Self::TransparencyLogBindingMismatch
            | Self::TransparencyLogResponseInvalid
            | Self::TraversalLimitExceeded
            | Self::UndeclaredBinary
            | Self::UndeclaredLibc
            | Self::UnexpectedArtifactType
            | Self::UnexpectedLayerMediaType
            | Self::UnexpectedManifestType
            | Self::UnfollowedRedirect
            | Self::UnknownEnvModifier
            | Self::UnparseableElf
            | Self::UnrecognizedDynamicLoader
            | Self::UnsafeDestination
            | Self::UnsupportedIndexFormat
            | Self::UnsupportedLogoFormat
            | Self::UnsupportedMediaType
            | Self::UnsupportedTransparencyLogEntryKind
            | Self::UseVersionMismatch
            | Self::UseVersionSinglePlatform
            | Self::VendorPathUnrepresentable
            | Self::VersionInvalid
            | Self::WalkedDigestMismatch
            | Self::WrongLayerCount
            | Self::YankedRefused => Some(ExitCode::DataError),
            Self::AmbiguousExtraCaCerts
            | Self::AmbiguousTrustRoot
            | Self::AuthEnvMissing
            | Self::BindingFromInvalid
            | Self::BindingPlatformInvalid
            | Self::BindingTableInvalid
            | Self::BindingValueInvalid
            | Self::BindingValueMissingRegistry
            | Self::CacheDirRefused
            | Self::CacheLimitInvalid
            | Self::CacheNotConfigured
            | Self::CiMissingEnv
            | Self::ConfigEditTooLarge
            | Self::ConfigFileTooLarge
            | Self::ConfigListTooLong
            | Self::ConfigParse
            | Self::ConfigPathContainsSeparator
            | Self::ConfigPathUnexpandable
            | Self::CredentialHelperNotOnPath
            | Self::CredentialHelperUnsafePath
            | Self::EnvrcExists
            | Self::ExtraCaCertsPemInvalid
            | Self::ExtraCaValueInvalid
            | Self::ExtraCaValueTooLarge
            | Self::ForbiddenRegistryTarget
            | Self::FulcioBadRequest
            | Self::GroupHoldsDirectBinding
            | Self::IndexCatalogThroughMirror
            | Self::IndexPublishersInvalid
            | Self::IndexPublishersMissing
            | Self::IndexSourceNotPublished
            | Self::InvalidAuthType
            | Self::InvalidEnv
            | Self::InvalidIndexUrl
            | Self::InvalidManagedConfigSource
            | Self::InvalidToolchainNameCharset
            | Self::LockDeclaredMismatch
            | Self::LockMissing
            | Self::LockRepositoryNotBare
            | Self::ManagedConfigContainsManagedSection
            | Self::ManagedConfigInvalid
            | Self::ManagedConfigKeyByPath
            | Self::ManagedConfigPayloadInvalidToml
            | Self::ManagedConfigPayloadTooLarge
            | Self::ManagedPathRelative
            | Self::MirrorConfigInvalid
            | Self::NoCredentialStore
            | Self::NoHostPlatformManifest
            | Self::PackageKeyInvalid
            | Self::PackageKeyMissingRegistry
            | Self::PatchConfigInvalid
            | Self::PatchProjectConfigUnreadable
            | Self::PatchSnapshotActive
            | Self::PatchSourceUnsynced
            | Self::PlainHttpIndexNotAllowed
            | Self::ProjectEnvInvalidKey
            | Self::ProjectEnvInvalidSeparator
            | Self::ProjectEnvInvalidValue
            | Self::ProjectEnvReservedKey
            | Self::ProjectEnvSeparatorEdgedValue
            | Self::ProjectEnvSeparatorOnNonList
            | Self::ProjectEnvUnknownModifier
            | Self::ProjectEnvUnknownValueField
            | Self::ProjectFileTooLarge
            | Self::ProjectManifestNotEditable
            | Self::ProjectTomlInvalid
            | Self::ProjectTomlSerialize
            | Self::RecordNameNotAFilename
            | Self::RecordSinkSymlink
            | Self::RecordTemplateNotUnique
            | Self::RecordTemplateUnknownPlaceholder
            | Self::RecordsRequiredWithoutSink
            | Self::RenderedConfigTooLarge
            | Self::RequiredPlatformInvalid
            | Self::RequiredPlatformMissing
            | Self::RequiredPlatformWithoutArch
            | Self::RequiredPlatformsEmpty
            | Self::ReservedGroupName
            | Self::RetiredEnv
            | Self::SecretReferenceInvalid
            | Self::SessionPathNotAbsolute
            | Self::SessionPathNotUtf8
            | Self::SessionPathUnencodable
            | Self::ShellSectionInProject
            | Self::SigstoreAuthorityInvalid
            | Self::SigstoreRekorUrlMissing
            | Self::SigstoreTableKeyMismatch
            | Self::SigstoreTrustedRootMissing
            | Self::SsrfForbiddenTarget
            | Self::SystemConfigInvalid
            | Self::TelemetrySectionInProject
            | Self::ToolSkippedOnPlatform
            | Self::ToolchainDirGroupOrWorldWritable
            | Self::ToolchainDirInaccessible
            | Self::ToolchainDirInsideGlobalToolchainTree
            | Self::ToolchainDirIsContainmentAnchor
            | Self::ToolchainDirNoContainmentAnchor
            | Self::ToolchainDirNotADirectory
            | Self::ToolchainDirNotOwnerOwned
            | Self::ToolchainDirOutsideHome
            | Self::ToolchainDirParentComponent
            | Self::ToolchainDirRelative
            | Self::ToolchainDirSystemPrefix
            | Self::ToolchainDirUnexpandable
            | Self::ToolchainNameControlCharacter
            | Self::ToolchainNameEmpty
            | Self::ToolchainNamePathPrefix
            | Self::ToolchainNameRelative
            | Self::ToolchainNameSeparator
            | Self::ToolchainNameTrailingDotOrSpace
            | Self::TrustPolicyInvalid
            | Self::TrustRootLoad
            | Self::TrustRootUnavailable
            | Self::TrustSigstoreRetired
            | Self::TrustedRootInvalid
            | Self::UnknownGroupSection
            | Self::UnsupportedDeclarationHashVersion
            | Self::UnsupportedLockVersion
            | Self::UpdateSectionInProject
            | Self::UseVersionInvalid
            | Self::UseVersionLoop
            | Self::UseVersionNoHome
            | Self::UseVersionTooOld
            | Self::UseVersionUnreadable
            | Self::WritablePackageInvalid => Some(ExitCode::ConfigError),
            Self::ArchiveIo
            | Self::BlobDirIo
            | Self::CacheEntryIo
            | Self::CacheLockIo
            | Self::CiExportWrite
            | Self::CiOutputFileWrite
            | Self::ClientIo
            | Self::CompressionCreate
            | Self::CompressionIo
            | Self::CompressionOpen
            | Self::ConfigEditIo
            | Self::ConfigEditMalformed
            | Self::ConfigEditParse
            | Self::ConfigIo
            | Self::CredentialStoreWrite
            | Self::DestinationCheckIo
            | Self::ExtraCaCertsReadFailed
            | Self::ExtraCaFileTooLarge
            | Self::ExtraCaUnreadable
            | Self::FileIo
            | Self::KeyUnreadable
            | Self::LibcLintRead
            | Self::ManagedConfigPayloadReadFailed
            | Self::ManagedConfigSnapshotWrite
            | Self::ManagedConfigStageFailed
            | Self::OutputWrite
            | Self::PackageFileIo
            | Self::PackageManagerInternalFile
            | Self::PatchBlobWriteFailed
            | Self::ProjectInternalFile
            | Self::ProjectIo
            | Self::ProjectRegistryIo
            | Self::RecordExemptionRefused
            | Self::RecordSerializeFailed
            | Self::RecordWriteFailed
            | Self::SameFilesystemCheckFailed
            | Self::SecretReferenceUnreadable
            | Self::SetupIo
            | Self::SymlinkWalkIo
            | Self::TrustRootUnreadable
            | Self::TrustedRootReadFailed
            | Self::UseVersionStartFailed => Some(ExitCode::IoError),
            Self::AttestationNotFound
            | Self::BindingNotFound
            | Self::BlobDirNotFound
            | Self::BlobNotFound
            | Self::BuildReceiptNotFound
            | Self::ConfigFileNotFound
            | Self::DependencyManifestNotFound
            | Self::DependencyNotFound
            | Self::DocumentNotFound
            | Self::ExportNotFound
            | Self::IndexManifestNotFound
            | Self::IndexPackageNotInCatalog
            | Self::IndexSignatureNotFound
            | Self::ManagedConfigInputNotFound
            | Self::ManagedConfigSourceNotFound
            | Self::ManifestNotFound
            | Self::NoIndexableTag
            | Self::NoSignaturesFound
            | Self::NoUsableBundle
            | Self::NotInIndex
            | Self::OwnerUnknown
            | Self::PackageNotFound
            | Self::PatchDescriptorVanished
            | Self::PatchSnapshotDescriptorMissing
            | Self::RepositoryNotFound
            | Self::RequiredPathMissing
            | Self::RootDocumentNotFound
            | Self::SelfUpdateNoRelease
            | Self::SymlinkNotFound
            | Self::TagNotFound
            | Self::TargetNotAnImageIndex
            | Self::TargetNotFound
            | Self::TemplateDependencyNotInstalled
            | Self::UnclaimedPackage
            | Self::UnresolvedTag
            | Self::UseVersionNotFound => Some(ExitCode::NotFound),
            Self::BindingAlreadyExists
            | Self::BindingAmbiguous
            | Self::BindingNotSelected
            | Self::BotIdentity
            | Self::ConfigPushPlatformRequiresLegacy
            | Self::CosignTagRequiresSignature
            | Self::DeleteNeedsTag
            | Self::DestinationNotADirectory
            | Self::DestinationNotEmpty
            | Self::DestinationThroughSymlink
            | Self::DocumentPushTagInvalid
            | Self::DuplicateBindingAcrossGroups
            | Self::DuplicateOwner
            | Self::EmptyGroupFilter
            | Self::ExportPlatformRequired
            | Self::ForgeKindUnknown
            | Self::ForgeTransportOperationUnsupported
            | Self::ForgeTransportUnsupported
            | Self::ForkHostMismatch
            | Self::ImageIndexNamedByDigest
            | Self::InvalidBindingName
            | Self::InvalidCommandLine
            | Self::InvalidEndpointUrl
            | Self::InvalidGroupName
            | Self::InvalidLayerRef
            | Self::InvalidOwnerLogin
            | Self::InvalidRepoCoordinate
            | Self::InvalidTag
            | Self::InvalidVersionSpec
            | Self::KeyReferenceInvalid
            | Self::MalformedRepository
            | Self::MetadataAmbiguous
            | Self::MetadataInvalidLayerPath
            | Self::MetadataRequired
            | Self::NestedNamespaceUnsupported
            | Self::NoActingIdentity
            | Self::NoCuratedTags
            | Self::NoIdentityProvided
            | Self::NoMatchingPlatform
            | Self::NoProject
            | Self::NoProjectIn
            | Self::OcxHomeNeedsNoConsent
            | Self::OwnerIdMismatch
            | Self::PlatformAmbiguous
            | Self::PlatformRequired
            | Self::ProjectAlreadyExists
            | Self::ProvenanceVersionUnsupported
            | Self::PruneDigestTag
            | Self::PruneNotAPrerelease
            | Self::PrunePackageNotBare
            | Self::RekorUploadRequiredForKeyless
            | Self::RemovedSpelling
            | Self::SelfForkRefused
            | Self::SymlinkRequiresTag
            | Self::TerminalOutputRefused
            | Self::UnknownGroup
            | Self::UnsignedTypeUnsupported
            | Self::Usage
            | Self::UseVersionNotApplicable
            | Self::UseVersionNotDeclared
            | Self::UsersApiUnavailable
            | Self::VendorOutputNotEmpty => Some(ExitCode::UsageError),
            Self::CacheEntryDenied
            | Self::CacheLockDenied
            | Self::ForgePublisherNotAllowlisted
            | Self::ForgePushRefused
            | Self::IdentityMismatch
            | Self::IdentityTokenFilePermissive
            | Self::IndexPublisherMismatch
            | Self::IssuerMismatch
            | Self::OidcPreCheckFailed
            | Self::PermissionDenied
            | Self::PublisherMismatch
            | Self::UnsignedRejectedByPolicy => Some(ExitCode::PermissionDenied),
            Self::CachePruneLocked
            | Self::ConfigEditLocked
            | Self::CredentialHelperTimeout
            | Self::CredentialLookupAborted
            | Self::EndpointUnresolvable
            | Self::ForgeNonFastForward
            | Self::ForgeStaleLease
            | Self::ForgeTransient
            | Self::ForgeTransportTransient
            | Self::FulcioUnavailable
            | Self::HostResolutionFailed
            | Self::IndexHttpTransient
            | Self::KeyBackendUnavailable
            | Self::MergeRequestUnconfirmed
            | Self::ObserveRaced
            | Self::OidcTokenUnavailable
            | Self::ProjectLocked
            | Self::PruneIndexStale
            | Self::PruneRefusedPending
            | Self::PruneTagStillPresent
            | Self::RegistryTransient
            | Self::ResolveTimeout
            | Self::ShortBlobRead
            | Self::SingleflightCapacityExceeded
            | Self::SingleflightTimeout
            | Self::TransparencyLogUnavailable
            | Self::TrustRootFetchFailed => Some(ExitCode::TempFail),
            Self::CacheReadOnly
            | Self::ConfigPushNoticeDenied
            | Self::CredentialHelperNotInstalled
            | Self::DocumentPushTagKindConflict
            | Self::DocumentPushTagOverwriteRefused
            | Self::DocumentSignatureRequired
            | Self::FrozenRefused
            | Self::IndexCatalogExpired
            | Self::IndexResolutionBlocked
            | Self::NoVerifyRefused
            | Self::OfflineAttestRefused
            | Self::OfflineManifestMissing
            | Self::OfflineMode
            | Self::OfflineSignRefused
            | Self::PatchPolicyBlocked
            | Self::ProjectResolutionBlocked
            | Self::PruneNoIndex
            | Self::PruneRefusedDurable
            | Self::PruneSharedVersion
            | Self::PublishersRequired
            | Self::UseVersionNotInstalled => Some(ExitCode::PolicyBlocked),
            Self::CatalogDocumentAbsent
            | Self::ForgeTransportFailed
            | Self::ForgeUnavailable
            | Self::GitUnavailable
            | Self::IndexHttpFailed
            | Self::RegistryUnavailable
            | Self::RegistryUnreachable
            | Self::SetupProfileSubprocess
            | Self::TransparencyLogKeyUnavailable
            | Self::TransparencyLogUnreachable => Some(ExitCode::Unavailable),
            Self::ConfigRequiresNewerOcx
            | Self::ForgeCapabilityUnavailable
            | Self::IndexPublishersUnrecognized
            | Self::PatchRuleUnsupported
            | Self::PublishersUnrecognized
            | Self::ReferrersUnsupported
            | Self::RegistryDeleteUnsupported
            | Self::UnsupportedKeyBackend => Some(ExitCode::Unsupported),
            Self::CredentialHelperFailed
            | Self::DockerCredentialRetrieval
            | Self::ForgeAuthFailed
            | Self::ForgeCredentialMissing
            | Self::ForgeProxyAuthFailed
            | Self::ForgePushAccessDenied
            | Self::IndexProxyAuthFailed
            | Self::LoginRejected
            | Self::OidcTokenRejected
            | Self::RegistryAuthFailed
            | Self::RegistryProxyAuthFailed
            | Self::SigstoreProxyAuthFailed => Some(ExitCode::AuthError),
            _ => None,
        }
    }
}

impl AttestationStatus {
    /// Whether the status is one the SDK vouches for as success. Any other, one it does not know included, is not.
    #[must_use]
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Succeeded)
    }
}

impl CapabilityStatus {
    /// Whether the status is one the SDK vouches for as success. Any other, one it does not know included, is not.
    #[must_use]
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Passed)
    }
}

impl ListingStatus {
    /// Whether the status is one the SDK vouches for as success. Any other, one it does not know included, is not.
    #[must_use]
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Succeeded)
    }
}

impl ScriptStatus {
    /// Whether the status is one the SDK vouches for as success. Any other, one it does not know included, is not.
    #[must_use]
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Passed)
    }
}

impl SlotStatus {
    /// Whether the status is one the SDK vouches for as success. Any other, one it does not know included, is not.
    #[must_use]
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Unchanged)
    }
}

impl SweptStatus {
    /// Whether the status is one the SDK vouches for as success. Any other, one it does not know included, is not.
    #[must_use]
    pub fn is_success(&self) -> bool {
        matches!(self, Self::Succeeded)
    }
}
