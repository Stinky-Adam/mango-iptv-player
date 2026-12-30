import { APP_INITIALIZER, NgModule } from '@angular/core';
import { BrowserModule } from '@angular/platform-browser';
import { BrowserAnimationsModule } from '@angular/platform-browser/animations';
import { AppRoutingModule } from './app-routing.module';
import { AppComponent } from './app.component';
import { NgbModalModule, NgbTooltipModule, NgbTypeaheadModule } from '@ng-bootstrap/ng-bootstrap';
import { FormsModule } from '@angular/forms';
import { MatMenuModule } from '@angular/material/menu'
import { MatDividerModule } from '@angular/material/divider'
import { KeyboardShortcutsModule } from 'ng-keyboard-shortcuts';
import { ToastrModule } from 'ngx-toastr';
import { provideAnimationsAsync } from '@angular/platform-browser/animations/async';
import { SetupComponent } from './setup/setup.component';
import { LoadingComponent } from './loading/loading.component';
import { SourceNameExistsValidator } from './setup/validators/source-name-exists-validator.directive';
import { NotEmptyValidatorDirective } from './setup/validators/not-empty-validator.directive';
import { HomeComponent } from './home/home.component';
import { ChannelTileComponent } from './channel-tile/channel-tile.component';
import { SettingsComponent } from './settings/settings.component';
import { SourceTileComponent } from './settings/source-tile/source-tile.component';
import { ErrorModalComponent } from './error-modal/error-modal.component';
import { EditChannelModalComponent } from './edit-channel-modal/edit-channel-modal.component';
import { EditGroupModalComponent } from './edit-group-modal/edit-group-modal.component';
import { GroupNameExistsValidator } from './edit-group-modal/validators/group-name-exists.directive';
import { DeleteGroupModalComponent } from './delete-group-modal/delete-group-modal.component';
import { ImportModalComponent } from './import-modal/import-modal.component';
import { ReorderDirective } from './home/reorder.directive';
import { RatingComponent } from "./channel-tile/rating.component";
import { AgeComponent } from "./details/age.component";
import { SeenDirective } from "./channel-tile/seen.directive";
import { WholeWordsDirective } from "./channel-tile/whole-words.directive";
import { NewModalComponent } from './new-modal/new-modal.component';
import { RefreshModalComponent } from './refresh/refresh-modal.component';
import { ConfirmModalComponent } from './confirm-modal/confirm-modal.component';
import { ResetModalComponent } from './reset-modal/reset-modal.component';
import { ConfirmDeleteModalComponent } from './confirm-delete-modal/confirm-delete-modal.component';
import { SavedFilesComponent } from "./saved/saved-files.component";
import { DownloadModalComponent } from "./saved/download-modal.component";
import { ProgrammeModalComponent } from "./guide/programme-modal.component";
import { SortButtonComponent } from './home/sort-button/sort-button.component';
import { DownloadManagerComponent } from './download-manager/download-manager.component';


import { EmbeddedPlayerComponent } from "./embedded-player/embedded-player.component";
import { YoutubeModalComponent } from "./embedded-player/youtube-modal.component";
import { TimelinePreviewComponent } from "./embedded-player/timeline-preview.component";
import { TrimBarComponent } from "./embedded-player/trim-bar.component";
import { YoutubePlayerComponent } from "./embedded-player/youtube-player.component";
import { SplitMenuComponent } from "./embedded-player/split-menu.component";
import { MultiviewComponent } from "./embedded-player/multiview.component";
import { PlayerOptionsComponent } from "./embedded-player/player-options.component";
import { SpeakerMenuComponent } from "./embedded-player/speaker-menu.component";
import { SubtitleOptionsComponent } from "./embedded-player/subtitle-options.component";
import { StreamDetailsComponent } from "./embedded-player/stream-details.component";
import { ChannelMenuComponent } from "./channel-menu/channel-menu.component";
import { ActorModalComponent } from "./details/actor-modal.component";
import { EditInfoModalComponent } from "./edit-info/edit-info-modal.component";
import { EditedModalComponent } from "./edit-info/edited-modal.component";
import { CastComponent } from "./details/cast.component";
import { GuideResultsComponent } from "./home/guide-results.component";
import { BadgeComponent } from "./sports/badge.component";
import { EditSportsModalComponent } from "./sports/edit-sports-modal.component";
import { TeamsModalComponent } from "./sports/teams-modal.component";
import { FormComponent } from "./sports/form.component";
import { MatchCardComponent } from "./sports/match-card.component";
import { MatchModalComponent } from "./sports/match-modal.component";
import { SportsButtonComponent } from "./sports/sports-button.component";
import { SportsPageComponent } from "./sports/sports-page.component";
import { ActorResultsComponent } from "./home/actor-results.component";
import { ContinueRowComponent } from "./home/continue-row.component";
import { DashboardComponent } from "./home/dashboard.component";
import { GreetingComponent } from "./home/greeting.component";
import { VoiceButtonComponent } from "./home/voice-button.component";
import { EditHomeModalComponent } from "./home/edit-home-modal.component";
import { SearchEverywhereComponent } from "./home/search-everywhere.component";
import { PopularRowComponent } from "./home/popular-row.component";
import { ScrollRowComponent } from "./home/scroll-row.component";
import { ChannelVersionsComponent } from "./embedded-player/channel-versions.component";
import { DetailsComponent } from "./details/details.component";
import { GuidePanelComponent } from "./guide/guide-panel.component";
import { TimelineComponent } from "./guide/timeline.component";
import { ExtraGuideModalComponent } from "./guide/extra-guide-modal.component";
import { IconComponent } from "./icon/icon.component";
import { ReminderMenuComponent } from "./guide/reminder-menu.component";
import { TourComponent } from "./tour/tour.component";
import { SidebarComponent } from "./sidebar/sidebar.component";
import { PicturePipe } from "./vpn/picture.pipe";
import { OwnWordsPipe } from "./platform.pipe";
import { VpnModalComponent } from "./vpn/vpn-modal.component";
import { VpnService } from "./vpn/vpn.service";

@NgModule({
  declarations: [
    AppComponent,
    SetupComponent,
    LoadingComponent,
    SourceNameExistsValidator,
    NotEmptyValidatorDirective,
    HomeComponent,
    ChannelTileComponent,
    SettingsComponent,
    SourceTileComponent,
    ErrorModalComponent,
    EditChannelModalComponent,
    EditGroupModalComponent,
    GroupNameExistsValidator,
    DeleteGroupModalComponent,
    ImportModalComponent,
    ConfirmModalComponent,
    ResetModalComponent,
    ConfirmDeleteModalComponent,
    ProgrammeModalComponent,
    SavedFilesComponent,
    DownloadModalComponent,
    RefreshModalComponent,
    NewModalComponent,
    ReorderDirective,
    WholeWordsDirective,
    SeenDirective,
    RatingComponent,
    AgeComponent,
    SortButtonComponent,
    DownloadManagerComponent,
    EmbeddedPlayerComponent,
    MultiviewComponent,
    SplitMenuComponent,
    YoutubeModalComponent,
    YoutubePlayerComponent,
    TimelinePreviewComponent,
    TrimBarComponent,
    PlayerOptionsComponent,
    ChannelVersionsComponent,
    SpeakerMenuComponent,
    SubtitleOptionsComponent,
    StreamDetailsComponent,
    ChannelMenuComponent,
    ActorModalComponent,
    EditInfoModalComponent,
    EditedModalComponent,
    CastComponent,
    ActorResultsComponent,
    GuideResultsComponent,
    BadgeComponent,
    EditSportsModalComponent,
    TeamsModalComponent,
    FormComponent,
    MatchCardComponent,
    MatchModalComponent,
    SportsButtonComponent,
    SportsPageComponent,
    ContinueRowComponent,
    PopularRowComponent,
    DashboardComponent,
    GreetingComponent,
    VoiceButtonComponent,
    EditHomeModalComponent,
    SearchEverywhereComponent,
    ScrollRowComponent,
    DetailsComponent,
    GuidePanelComponent,
    TimelineComponent,
    ExtraGuideModalComponent,
    IconComponent,
    SidebarComponent,
    TourComponent,
    ReminderMenuComponent,
    VpnModalComponent,
    PicturePipe,
    OwnWordsPipe,
  ],
  imports: [
    BrowserModule,
    FormsModule,
    BrowserAnimationsModule,
    AppRoutingModule,
    NgbTooltipModule,
    // Long enough for a confirmation. Problems stay longer, see error.service.ts
    ToastrModule.forRoot({ closeButton: true, timeOut: 3000 }),
    KeyboardShortcutsModule.forRoot(),
    MatMenuModule,
    MatDividerModule,
    NgbModalModule,
    NgbTypeaheadModule
  ],
  providers: [
    provideAnimationsAsync(),
    { provide: APP_INITIALIZER, multi: true, deps: [VpnService], useFactory: (vpn: VpnService) => () => vpn.start() }
  ],
  bootstrap: [AppComponent]
})
export class AppModule { }
